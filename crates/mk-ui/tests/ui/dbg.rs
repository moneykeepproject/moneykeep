use crate::common::*;
use mk_gui::Role;
#[test]
fn dbg_rail() {
    let (h, _b) = harness_with_chart();
    for n in h.query_all_by_role(Role::Tab) { eprintln!("DBG tab {:?}", n); }
    for n in h.query_all_by_label_contains("register") { eprintln!("DBG reg {:?} {:?}", n, n.on_screen()); }
}
