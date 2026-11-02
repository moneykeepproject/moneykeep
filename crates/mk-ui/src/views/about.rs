//! The About MoneyKeep dialog (ui-slint.md): name, tag line, version and build,
//! MoneyKeep's licence, the third-party licences, and Slint's About widget
//! (Slint Royalty-free License 2.0, section 2(a)). Reachable from the top bar's
//! "i" button and the start screen's "About" link.

use gui::{RichText, Ui};

use super::App;

/// Third-party components with licences other than MoneyKeep's own, as listed in
/// NOTICE and ATTRIBUTION.md.
pub(crate) const THIRD_PARTY: &[(&str, &str)] = &[
    ("Slint", "Slint Royalty-free License 2.0"),
    (
        "Inter (the font Slint embeds in the phone app)",
        "SIL Open Font License 1.1",
    ),
    (
        "Other Rust libraries",
        "MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0, BSL-1.0 or Unicode-3.0 (see ATTRIBUTION.md)",
    ),
];

/// The build: version and target.
pub(crate) fn build_text() -> String {
    format!(
        "Version {} ({} build)",
        env!("CARGO_PKG_VERSION"),
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    )
}

/// Open the dialog.
pub(crate) fn open(app: &mut App) {
    app.about_open = true;
}

/// The dialog, when open.
pub(crate) fn dialog(app: &mut App, ui: &mut Ui) {
    if !app.about_open {
        return;
    }
    let modal = gui::Modal::new(gui::Id::new("about-moneykeep")).show(ui.ctx(), |ui| {
        ui.set_width(420.0);
        ui.heading("About MoneyKeep");
        ui.label(RichText::new(mk_core::brand::PRODUCT).strong().size(18.0));
        ui.label(mk_core::brand::TAGLINE);
        ui.label(build_text());
        ui.label("MoneyKeep is licensed under MIT OR Apache-2.0.");
        ui.add_space(6.0);
        ui.label(RichText::new("Third-party licences").strong());
        for (name, licence) in THIRD_PARTY {
            ui.label(format!("{name}: {licence}"));
        }
        ui.add_space(6.0);
        ui.add(gui::AboutSlint::new());
        ui.add_space(6.0);
        ui.button("Close").clicked()
    });
    if modal.inner || modal.should_close() {
        app.about_open = false;
    }
}
