//! Issue #227 — https://github.com/HFunction2013/terminal_chat/issues/227
//!
//! Sidebar single click prefills/inserts, double click activates the section
//! action; the built-in cli-standard sidebar templates bind both actions.

#[test]
fn sidebar_click_and_double_click_are_tracked() {
    use crate::issue::scenarios::{self, Kind};

    let table = scenarios::all();
    let found: Vec<_> = table.iter().filter(|s| s.issue == 227).collect();
    assert!(!found.is_empty(), "issue #227 must stay in the scenario table");
    assert!(found.iter().any(|s| matches!(&s.kind,
        Kind::Unit { pkg, filter, .. }
            if pkg == "cli" && filter.contains("view_sidebar_single_click_prefills"))));
    assert!(found.iter().any(|s| matches!(&s.kind,
        Kind::Unit { pkg, filter, .. }
            if pkg == "cli-standard" && filter.contains("every_side_item_has_registered"))));
}
