//! app-desktop.md acceptance tests, driven through the accessibility tree.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use egui::Key;
use egui_kittest::kittest::Queryable;
use mc_ui::{App, AppEvent, Screen, UserConfig};

#[test]
fn app_desktop_at1_create_book_from_start_screen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("household.moneykeep");
    let app = App::new(
        Box::new(LocalBackend {
            session: None,
            name: None,
        }),
        UserConfig::default(),
    );
    let mut h = harness(app);
    assert_eq!(h.state().screen(), Screen::Start);
    assert!(has(&h, "Create a new book"));
    h.get_by_label("Book name").focus();
    h.run();
    // Replace the default name.
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.get_by_label("Book name").type_text("Household");
    h.run();
    click(&mut h, "Create book…");
    let evs = events(&mut h);
    assert_eq!(
        evs,
        [AppEvent::ChooseNewBookPath {
            name: "Household".into(),
            currency: "USD".into()
        }]
    );
    // The app shell shows the save dialog, then calls create_book with the path.
    h.state_mut()
        .create_book(path.to_str().unwrap(), "Household", "USD");
    h.run();
    assert_eq!(h.state().screen(), Screen::Main);
    assert!(has(&h, "Household"), "book name in the top bar");
    assert!(
        has(&h, "Account Opening Balances"),
        "Opening Balances in the sidebar"
    );
    assert!(path.exists());
    assert_eq!(h.state().config.recent, [path.to_str().unwrap().to_owned()]);
}
