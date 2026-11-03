//! The layer end to end on Slint's testing backend: widgets are found by their
//! accessible names, clicks and typing reach the UI code.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use mk_gui::{ComboBox, Grid, Role, ScrollArea, TextEdit, vec2};
use mk_gui_slint::testing::Harness;

#[derive(Default)]
struct State {
    clicks: u32,
    name: String,
    checked: bool,
    choice: usize,
}

fn app(ui: &mut mk_gui::Ui, s: &mut State) {
    ui.heading("Smoke");
    ui.label(format!("Clicked {} times", s.clicks));
    if ui.button("Click me").clicked() {
        s.clicks += 1;
    }
    ui.add(TextEdit::singleline(&mut s.name).hint_text("Name"))
        .accessible_name("Name");
    ui.checkbox(&mut s.checked, "Remember");
    ComboBox::from_id_salt("choice")
        .selected_text(["Apples", "Pears"][s.choice])
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut s.choice, 0, "Apples");
            ui.selectable_value(&mut s.choice, 1, "Pears");
        })
        .response
        .accessible_name("Fruit");
    Grid::new("g").num_columns(2).show(ui, |ui| {
        ui.label("A");
        ui.label("1");
        ui.end_row();
        ui.label("Longer cell");
        ui.label("2");
        ui.end_row();
    });
    ScrollArea::vertical().max_height(80.0).show(ui, |ui| {
        for i in 0..50 {
            ui.label(format!("Row {i}"));
        }
    });
}

#[test]
fn widgets_respond_through_the_testing_backend() {
    let mut h = Harness::builder()
        .with_size(vec2(800.0, 600.0))
        .build_ui_state(app, State::default());
    assert!(
        h.query_by_label("Clicked 0 times").is_some(),
        "{:?}",
        h.all_labels()
    );
    h.get_by_label("Click me").click();
    h.run();
    assert!(
        h.query_by_label("Clicked 1 times").is_some(),
        "{:?}",
        h.all_labels()
    );

    h.get_by_label("Name").focus();
    h.run();
    h.get_by_label("Name").type_text("Ada");
    h.run();
    assert_eq!(h.state().name, "Ada");
    assert_eq!(h.get_by_label("Name").value().as_deref(), Some("Ada"));

    h.get_by_label("Remember").click();
    h.run();
    assert!(h.state().checked);
    assert_eq!(
        h.get_by_label("Remember").toggled(),
        Some(mk_gui::accesskit::Toggled::True)
    );

    h.get_by_role_and_label(Role::ComboBox, "Fruit").click();
    h.run();
    h.get_by_label("Pears").click();
    h.run();
    assert_eq!(h.state().choice, 1);
    assert_eq!(h.get_by_label("Fruit").value().as_deref(), Some("Pears"));

    // Grid columns line up.
    let a = h.get_by_label("1").rect();
    let b = h.get_by_label("2").rect();
    assert!((a.left() - b.left()).abs() < 0.5, "{a:?} {b:?}");
    assert!(h.get_by_label("Longer cell").rect().right() < b.left());

    // Rows below the scroll area's height are clipped but still laid out.
    assert!(h.query_by_label("Row 49").is_some());
}
