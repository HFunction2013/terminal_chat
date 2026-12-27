//! Issue #226 — https://github.com/HFunction2013/terminal_chat/issues/226
//!
//! GUI menu titles and entries are painted pure white.

#[test]
fn white_gui_menu_text_is_tracked() {
    use crate::issue::scenarios::{self, Kind};

    let table = scenarios::all();
    let found: Vec<_> = table.iter().filter(|s| s.issue == 226).collect();
    assert!(!found.is_empty(), "issue #226 must stay in the scenario table");
    assert!(found.iter().any(|s| matches!(&s.kind,
        Kind::Unit { pkg, filter, .. }
            if pkg == "cli" && filter.contains("menu_entries_use_pure_white_text"))));
    let source = include_str!("../../../../../crates/cli/src/gui/imp_b1.rs");
    assert!(source.contains("Color32::WHITE"), "menu entries set pure white");
}
