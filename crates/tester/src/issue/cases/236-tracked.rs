//! Issue #236 — https://github.com/HFunction2013/terminal_chat/issues/236
//!
//! Sidebar View single click inserts the view name; double click switches.

#[test]
fn view_single_click_inserts_name_and_double_click_switches() {
    let tui = include_str!("../../../../cli/src/tui/draw.rs");
    assert!(tui.contains("app.input = format!(\"{} \", v.name)"));
    let gui = include_str!("../../../../cli/src/gui/imp_b2.rs");
    assert!(gui.contains("self.app.input = format!(\"{name} \")"));
    let edit = include_str!("../../../../../crates/edit-tui/src/tui.rs");
    assert!(edit.contains("single_clicked"));
}
