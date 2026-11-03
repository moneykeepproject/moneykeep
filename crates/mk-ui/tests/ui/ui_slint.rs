//! ui-slint.md acceptance tests: the move to Slint (About dialog, theme and style,
//! licence policy, no egui left).

use crate::common::*;
use mk_gui::Role;

fn about_shown(h: &mk_gui_slint::testing::Harness<'static, mk_ui::App>) {
    assert!(
        h.query_by_role_and_label(Role::Label, "About MoneyKeep")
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
        h.query_by_role_and_label(Role::Group, "About Slint")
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
        h.query_by_role_and_label(Role::Group, "About Slint")
            .is_none()
    );
    // From the start screen's footer link.
    click(&mut h, "Close book");
    h.run();
    click(&mut h, "About");
    about_shown(&h);
}

/// AT3: the app follows the operating system's light/dark setting by default and
/// is drawn with Slint's Fluent style.
#[test]
fn ui_slint_at3_follows_system_theme_with_fluent_style() {
    let (mut h, _b) = harness_with_chart();
    assert_eq!(h.state().config.theme, mk_ui::Theme::System);
    h.ctx.set_system_dark(true);
    assert!(h.ctx.dark_mode());
    h.ctx.set_system_dark(false);
    assert!(!h.ctx.dark_mode());
    h.run();
    let build = include_str!("../../../mk-gui-slint/build.rs");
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
