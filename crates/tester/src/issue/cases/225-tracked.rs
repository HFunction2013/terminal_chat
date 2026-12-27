//! Issue #225 — https://github.com/HFunction2013/terminal_chat/issues/225
//!
//! `/` is the command prefix, the prompt is `>` / REPL `tc>`, and
//! `PREFER_NAKED_COMMANDS` routes bare input accordingly.

#[test]
fn slash_command_routing_is_tracked() {
    use crate::issue::scenarios::{self, Kind};

    let table = scenarios::all();
    let found: Vec<_> = table.iter().filter(|s| s.issue == 225).collect();
    assert!(!found.is_empty(), "issue #225 must stay in the scenario table");
    assert!(found.iter().any(|s| matches!(&s.kind,
        Kind::Unit { pkg, filter, .. }
            if pkg == "cli" && filter.contains("input_route::tests::"))));
    assert!(found.iter().any(|s| matches!(&s.kind,
        Kind::Unit { pkg, filter, .. }
            if pkg == "cli" && filter.contains("slash_prefix_completes_subcommands"))));
}
