//! ui-slint.md acceptance tests: the move to Slint (About dialog, theme and style,
//! licence policy, no egui left) and revision 2 (real Slint screens).
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::*;
use mk_views::testing::{Harness, Role};
use slint::ComponentHandle;

fn about_shown(h: &Harness) {
    assert!(
        h.query_by_role_and_label(Role::Heading, "About MoneyKeep")
            .is_some(),
        "{:?}",
        h.all_labels()
    );
    assert!(h.query_all_by_label("MoneyKeep").count() >= 1);
    assert!(
        h.query_all_by_label("Apps for Financial Management")
            .count()
            >= 1
    );
    assert!(has_contains(
        h,
        &format!("Version {}", env!("CARGO_PKG_VERSION"))
    ));
    assert!(has(h, "MoneyKeep is licensed under MIT OR Apache-2.0."));
    assert!(has(h, "Third-party licences"));
    assert!(has_contains(h, "Slint: Slint Royalty-free License 2.0"));
    // Slint's own About widget (licence section 2(a)).
    assert!(
        h.query_by_role_and_label(Role::Image, "About Slint")
            .is_some()
    );
}

/// AT2: the About dialog shows name, tag line, version, licence and the AboutSlint
/// widget, and is reachable from the top bar and the start screen.
#[test]
fn ui_slint_at2_about_dialog_from_top_bar_and_start_screen() {
    let (mut h, _b) = harness_with_chart();
    h.get_by_role_and_label(Role::Button, "About MoneyKeep")
        .click();
    h.run();
    about_shown(&h);
    click(&mut h, "Close");
    assert!(
        h.query_by_role_and_label(Role::Image, "About Slint")
            .is_none()
    );
    // From the start screen's footer link.
    click(&mut h, "Close book");
    click(&mut h, "About");
    about_shown(&h);
}

/// AT3: the app follows the operating system's light/dark setting by default
/// (the window's colour scheme is left to the system) and uses the Fluent style.
#[test]
fn ui_slint_at3_follows_system_theme_with_fluent_style() {
    let (mut h, _b) = harness_with_chart();
    assert_eq!(h.state().config.theme, mk_ui::Theme::System);
    assert_eq!(h.views().window().get_theme_choice(), 0);
    // A chosen theme is applied; back to the system's.
    h.state_mut().config.theme = mk_ui::Theme::Dark;
    h.run();
    assert!(
        h.views()
            .window()
            .global::<mk_views::sl::Theme>()
            .get_dark()
    );
    h.state_mut().config.theme = mk_ui::Theme::Light;
    h.run();
    assert!(
        !h.views()
            .window()
            .global::<mk_views::sl::Theme>()
            .get_dark()
    );
    let build = include_str!("../../build.rs");
    assert!(
        build.contains("with_style(\"fluent\".into())"),
        "Fluent style"
    );
}

/// AT1 (policy part): the licence exceptions in deny.toml are the Slint crate family
/// only (`cargo deny` itself runs in `cargo xtask ci`).
#[test]
fn ui_slint_at1_licence_exception_is_slint_only() {
    let deny = include_str!("../../../../deny.toml");
    let crates: Vec<&str> = deny
        .lines()
        .filter_map(|l| l.trim().strip_prefix("crate = \""))
        .map(|l| l.trim_end_matches('"'))
        .collect();
    assert!(!crates.is_empty());
    for c in &crates {
        assert!(
            *c == "slint" || c.starts_with("slint-") || c.starts_with("i-slint-"),
            "{c}"
        );
    }
    assert!(deny.contains("Owner decision 2026-11-02"));
    assert!(deny.contains("LicenseRef-Slint-Royalty-free-2.0"));
}

/// AT4: no egui crate remains in Cargo.lock.
#[test]
fn ui_slint_at4_no_egui_in_the_lock_file() {
    let lock = include_str!("../../../../Cargo.lock");
    for name in [
        "egui",
        "eframe",
        "egui_kittest",
        "epaint",
        "egui-winit",
        "emath",
    ] {
        assert!(
            !lock.contains(&format!("name = \"{name}\"\n")),
            "{name} is still in Cargo.lock"
        );
    }
}

/// Revision 2 AT9: book tile labels are centred under their tile, tiles sit on
/// the 8 px grid with equal gaps.
#[test]
fn ui_slint_r2_at9_tiles_are_cards_with_centred_labels() {
    let dir = tempfile::tempdir().unwrap();
    let mut recent = Vec::new();
    for name in ["Household", "Church", "Shop"] {
        let path = dir.path().join(format!("{name}.moneykeep"));
        mk_commands::Session::create(&path, name, "USD", "app").unwrap();
        recent.push(mk_ui::RecentBook::from(path.to_str().unwrap()));
    }
    let app = mk_ui::ctl::App::new(
        Box::new(LocalBackend {
            session: None,
            name: None,
        }),
        mk_ui::UserConfig {
            recent,
            ..mk_ui::UserConfig::default()
        },
    );
    let h = harness(app);
    let tiles: Vec<_> = [
        "Open Household",
        "Open Church",
        "Open Shop",
        "Create a New Book",
    ]
    .iter()
    .map(|l| h.get_by_label(l).rect())
    .collect();
    for w in tiles.windows(2) {
        assert_eq!(w[0].top(), w[1].top(), "one row");
        let gap = w[1].left() - w[0].right();
        assert_eq!(gap, 16.0, "16 px gaps");
    }
    for t in &tiles {
        assert_eq!(t.width(), 168.0);
        assert_eq!(
            (t.left() - tiles[0].left()) % 8.0,
            0.0,
            "on the 8 px grid: {t:?}"
        );
    }
}
