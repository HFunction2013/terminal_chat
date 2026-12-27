//! Issue #228 — https://github.com/HFunction2013/terminal_chat/issues/228
//!
//! Nested subcommand completion (`ui component`) lists children from the
//! deepest committed path and the CLI registers the UI_COMPONENT category.

#[test]
fn nested_subcommand_completion_is_tracked() {
    use crate::issue::scenarios::{self, Kind};

    let table = scenarios::all();
    let found: Vec<_> = table.iter().filter(|s| s.issue == 228).collect();
    assert!(!found.is_empty(), "issue #228 must stay in the scenario table");
    assert!(found.iter().any(|s| matches!(&s.kind,
        Kind::Unit { pkg, filter, .. }
            if pkg == "cli-core" && filter.contains("nested_subcommand_paths"))));
    assert!(found.iter().any(|s| matches!(&s.kind,
        Kind::Unit { pkg, filter, .. }
            if pkg == "cli" && filter.contains("nested_subcommand_paths_complete"))));
    let source = include_str!("../../../../../crates/plugins/cli-standard/src/lib.rs");
    assert!(source.contains("UI_COMPONENT"), "cli-standard registers UI_COMPONENT completion");
}
