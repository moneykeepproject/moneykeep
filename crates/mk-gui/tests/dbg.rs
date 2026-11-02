#![allow(clippy::unwrap_used, clippy::panic, clippy::print_stdout)]
use mk_gui::testing::Harness;
#[derive(Default)]
struct S {
    open: bool,
    text: String,
    want_focus: bool,
}
#[test]
fn dbg() {
    let mut h = Harness::builder().build_ui_state(
        |ui, s: &mut S| {
            let (rect, resp) =
                ui.allocate_exact_size(mk_gui::vec2(200.0, 30.0), mk_gui::Sense::click());
            ui.put(rect, mk_gui::Label::new("Nails"));
            if resp.clicked() {
                s.open = true;
                s.want_focus = true;
            }
            if s.open {
                let r = ui
                    .add(mk_gui::TextEdit::singleline(&mut s.text))
                    .accessible_name("Edit memo");
                if std::mem::take(&mut s.want_focus) {
                    r.request_focus();
                }
            }
        },
        S::default(),
    );
    h.get_by_label("Nails").click();
    h.run();
    println!(
        "focused {:?} open {}",
        h.get_by_label("Edit memo").is_focused(),
        h.state().open
    );
    h.run();
    println!("focused2 {:?}", h.get_by_label("Edit memo").is_focused());
}
