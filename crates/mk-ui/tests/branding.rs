//! branding.md acceptance tests at the UI: the start screen's name and tag line
//! (AT2), books with the old extension and Rename file to .moneykeep (AT3), and
//! definition files with the old extension and format key (AT6).
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use egui_kittest::kittest::Queryable;
use mk_commands::Session;
use mk_core::legacy;
use mk_ui::{App, AppEvent, RecentBook, Screen, UserConfig};
use serde_json::json;

fn start_app(recent: Vec<RecentBook>) -> App {
    App::new(
        Box::new(LocalBackend {
            session: None,
            name: None,
        }),
        UserConfig {
            recent,
            ..UserConfig::default()
        },
    )
}

/// AT2: the start screen shows "MoneyKeep" and "Apps for Financial Management".
#[test]
fn branding_at2_start_screen_name_and_tag_line() {
    let mut h = harness(start_app(Vec::new()));
    h.run();
    assert!(has(&h, "MoneyKeep"));
    assert!(has(&h, "Apps for Financial Management"));
}

/// AT3: a book with the old extension opens; its tile menu offers Rename file to
/// .moneykeep, which renames it on disk and updates the recent list and the tile
/// picture; books with the new extension do not offer it.
#[test]
fn branding_at3_old_extension_opens_and_renames() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join(format!("Home.{}", legacy::BOOK_EXTENSION));
    let old_path = old.to_str().unwrap().to_owned();
    drop(Session::create(&old, "Home", "USD", "test").unwrap());
    let new_book = dir.path().join("Shop.moneykeep");
    drop(Session::create(&new_book, "Shop", "USD", "test").unwrap());

    let mut h = harness(start_app(vec![
        old_path.clone().into(),
        new_book.to_str().unwrap().to_owned().into(),
    ]));
    h.run();
    // The old file opens as before.
    h.state_mut().open_book(&old_path);
    h.run();
    assert_eq!(h.state().screen(), Screen::Main);
    h.state_mut().close_book();
    h.run();
    assert_eq!(h.state().screen(), Screen::Start);
    // A cached tile picture (opening refreshed the cache, so set it afterwards).
    TILE_IMAGES.with(|m| m.borrow_mut().insert(old_path.clone(), vec![9, 9]));

    // A new-extension book has no rename item.
    h.get_by_label("Open Shop").click_secondary();
    h.run();
    assert!(h.query_by_label("Rename file to .moneykeep").is_none());
    h.key_press(egui::Key::Escape);
    h.run();

    h.get_by_label("Open Home").click_secondary();
    h.run();
    events(&mut h);
    h.get_by_label("Rename file to .moneykeep").click();
    h.run();
    let renamed = dir.path().join("Home.moneykeep");
    assert!(renamed.is_file());
    assert!(!old.exists());
    let paths: Vec<String> = h
        .state()
        .config
        .recent
        .iter()
        .map(|r| r.path.clone())
        .collect();
    assert_eq!(paths[0], renamed.to_str().unwrap());
    assert_eq!(paths.len(), 2);
    let new_path = renamed.to_str().unwrap().to_owned();
    assert_eq!(
        TILE_IMAGES.with(|m| m.borrow().get(&new_path).cloned()),
        Some(vec![9, 9])
    );
    assert!(TILE_IMAGES.with(|m| m.borrow().get(&old_path).is_none()));
    assert!(events(&mut h).contains(&AppEvent::ConfigChanged));
    // The renamed book opens.
    h.state_mut().open_book(&new_path);
    h.run();
    assert_eq!(h.state().screen(), Screen::Main);
}

/// AT6: a definition file with the old extension and the old format key installs
/// (dropped); exports are `.mkdef` with the new key.
#[test]
fn branding_at6_old_definition_files_install() {
    let (mut h, _b) = harness_with_chart();
    let old = String::from_utf8(fixture("definitions/starter.mkdef"))
        .unwrap()
        .replace("moneykeep_definition", legacy::DEFINITION_HEADER);
    let name = format!("starter.{}", legacy::DEFINITION_EXTENSION);
    h.state_mut().import_file(&name, old.as_bytes());
    h.run();
    assert!(has(&h, "Install Starter kit 1.0.0"));
    click(&mut h, "Install selected");
    assert!(has_contains(&h, "Installed Starter kit: 4 items"));
    let out = cmd(
        &mut h,
        "definition.export",
        json!({"id": "org.example.mine", "name": "Mine", "version": "1.0.0",
               "categories": ["Expenses:Food"]}),
    );
    assert_eq!(out["file_name"], "org.example.mine-1.0.0.mkdef");
    let content = out["content"].as_str().unwrap();
    assert!(
        content.contains("\nmoneykeep_definition = 1\n"),
        "{content}"
    );
    assert!(!content.contains(legacy::DEFINITION_HEADER));
}
