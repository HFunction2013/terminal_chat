//! Issue #233 — https://github.com/HFunction2013/terminal_chat/issues/233
//!
//! Order-independent tcclirc `# default mode` and `# Initial plugin` defaults.

#[test]
fn tcclirc_default_mode_and_initial_plugin_are_tracked() {
    use crate::issue::scenarios::{self, Kind};

    let table = scenarios::all();
    let found: Vec<_> = table.iter().filter(|s| s.issue == 233).collect();
    assert!(!found.is_empty(), "issue #233 must stay in the scenario table");
    for filter in [
        "rc::tests::startup_directives_are_order_independent",
        "rc::tests::startup_directives_accept_spacing_case",
        "tests::default_rc_declares_both_order_independent_headers",
        "tests::frontend_priority_cli_flags_over_rc_default",
        "tests::initial_plugin_uses_rc_value",
        "tests::later_rc_file_defaults_override_earlier_ones",
    ] {
        assert!(
            found.iter().any(|s| matches!(&s.kind,
                Kind::Unit { pkg, filter: f, .. } if pkg == "cli" && f.contains(filter))),
            "missing scenario for {filter}"
        );
    }
}
