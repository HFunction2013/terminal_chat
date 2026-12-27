//! Issue #231 — https://github.com/HFunction2013/terminal_chat/issues/231
//!
//! connect uses the unified multi-field form with all connection settings.

#[test]
fn unified_connect_form_is_tracked() {
    use crate::issue::scenarios::{self, Kind};

    let table = scenarios::all();
    let found: Vec<_> = table.iter().filter(|s| s.issue == 231).collect();
    assert!(!found.is_empty(), "issue #231 must stay in the scenario table");
    assert!(
        found.iter().any(|s| matches!(&s.kind,
            Kind::Unit { pkg, filter, .. }
                if pkg == "cli" && filter.contains("connect_form_shows_all_fields_and_submits_settings"))),
        "TUI connect form scenario missing"
    );
    assert!(
        found.iter().any(|s| matches!(&s.kind,
            Kind::Unit { pkg, filter, .. }
                if pkg == "cli-standard" && filter.contains("connect_form_exposes_all_connection_fields"))),
        "cli-standard connect form scenario missing"
    );
}
