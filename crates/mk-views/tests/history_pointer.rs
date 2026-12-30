//! history-page.md test 21, on the drawn window: with the pointer anywhere in a row that
//! row alone is highlighted, nothing pops up over the rows below, and a click opens it.
//! (A test program of its own: it draws with the system's fonts, see `init_rendering`.)
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::float_arithmetic,
    clippy::indexing_slicing
)]

use mk_commands::Session;
use mk_ui::ctl::App;
use mk_ui::{Backend, UiError, UserConfig};
use mk_views::testing::{Harness, Key, Pixels, Rect, init_rendering, pos2};
use serde_json::{Value, json};
use slint::LogicalPosition;
use slint::platform::WindowEvent;

struct Local(Session);

impl Backend for Local {
    fn invoke(&mut self, command: &str, args: Value) -> Result<Value, UiError> {
        self.0
            .invoke(command, args)
            .map_err(|e| UiError::new(e.code(), e.to_string()))
    }
    fn book_name(&self) -> Option<String> {
        Some("Sample".into())
    }
    fn create_book(&mut self, _: &str, _: &str, _: &str, _: Option<&str>) -> Result<(), UiError> {
        Ok(())
    }
    fn open_book(&mut self, _: &str) -> Result<(), UiError> {
        Ok(())
    }
    fn close_book(&mut self) {}
}

/// A row on the page: its payee and where it is.
struct Seen {
    payee: String,
    rect: Rect,
}

/// The rows wholly on the page (not under its title or cut at the bottom).
fn rows(h: &Harness) -> Vec<Seen> {
    h.query_all_by(|n| n.tag() == "row")
        .filter(|n| n.rect().top() > 120.0 && n.rect().bottom() < 870.0)
        .map(|n| {
            let label = n.label().unwrap();
            let at = label.find("Payee ").unwrap();
            Seen {
                payee: label[at..at + 8].to_owned(),
                rect: n.rect(),
            }
        })
        .collect()
}

fn drawn(h: &Harness) -> Pixels {
    let shot = h.window().take_snapshot().unwrap();
    Pixels {
        width: shot.width(),
        height: shot.height(),
        scale: h.window().scale_factor(),
        rgba: shot.as_bytes().to_vec(),
    }
}

/// The rows drawn on another colour than the page's: looked at in the space left of
/// their first text, near their top and bottom. (Inside the ring of the row that has the
/// keyboard's focus.)
fn highlighted(h: &Harness, rows: &[Seen]) -> Vec<String> {
    let (px, plain) = (drawn(h), h.theme_color("surface"));
    rows.iter()
        .filter(|r| {
            [r.rect.top() + 4.0, r.rect.bottom() - 4.0]
                .iter()
                .any(|y| px.at(r.rect.left() + 5.0, *y) != plain)
        })
        .map(|r| r.payee.clone())
        .collect()
}

#[test]
fn the_row_under_the_pointer_is_the_one_highlighted_and_opened() {
    init_rendering();
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::create(&dir.path().join("p.moneykeep"), "Sample", "USD", "app").unwrap();
    for (name, ty, sub) in [
        ("Everyday Checking", "asset", "bank"),
        ("Household", "expense", "expense"),
    ] {
        s.invoke(
            "account.create",
            json!({"name": name, "type": ty, "subtype": sub}),
        )
        .unwrap();
    }
    for i in 10..55 {
        s.invoke(
            "txn.create",
            json!({"date": "2026-10-04", "payee": format!("Payee {i} with a long name"), "splits": [
                {"account": "Household", "value": "10.00"},
                {"account": "Everyday Checking", "value": "-10.00"}]}),
        )
        .unwrap();
    }
    let mut app = App::new(Box::new(Local(s)), UserConfig::default());
    app.open_view_spec("history");
    let mut h = Harness::with_size(app, 1280.0, 900.0);
    h.run_steps(2);
    for scrolled in [false, true] {
        if scrolled {
            h.window().dispatch_event(WindowEvent::PointerScrolled {
                position: LogicalPosition::new(700.0, 500.0),
                delta_x: 0.0,
                delta_y: -313.0,
            });
            h.run_steps(4);
        }
        let all = rows(&h);
        assert!(all.len() > 10, "{}", all.len());
        let (middle, last) = (all.len() / 2, all.len() - 1);
        let look: &[usize] = if scrolled {
            &[middle]
        } else {
            &[0, middle, last]
        };
        for &i in look {
            let (r, payee) = (all[i].rect, &all[i].payee);
            // Between When and What, over Details, and over the word at the row's end.
            for x in [255.0, 700.0, r.right() - 20.0] {
                for y in [r.top() + 1.0, r.center().y, r.bottom() - 1.0] {
                    h.hover_at(pos2(x, y));
                    h.run_steps(1);
                    assert_eq!(highlighted(&h, &all), [payee.as_str()], "at {x}, {y}");
                }
            }
            // Over the Details text, where one used to open.
            h.hover_at(pos2(700.0, r.center().y));
            h.run_steps(6);
            assert_eq!(h.tooltip(), None, "{payee}");
            h.click_at(pos2(700.0, r.center().y));
            h.run_steps(2);
            let opened = format!("Transaction: {payee} with a long name");
            assert!(h.query_by_label(&opened).is_some(), "{opened}");
            h.key_press(Key::Escape);
            h.run_steps(2);
        }
    }
}
