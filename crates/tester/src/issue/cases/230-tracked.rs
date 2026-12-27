//! Issue #230 — https://github.com/HFunction2013/terminal_chat/issues/230
//!
//! Command forms render all fields in one modal and are auto-derived from
//! commands.yaml when no hand-written spec exists.

#[test]
fn unified_multi_field_forms_are_tracked() {
    use crate::issue::scenarios::{self, Kind};

    let table = scenarios::all();
    let found: Vec<_> = table.iter().filter(|s| s.issue == 230).collect();
    assert!(!found.is_empty(), "issue #230 must stay in the scenario table");
    assert!(
        found.iter().any(|s| matches!(&s.kind,
            Kind::Unit { pkg, filter, .. }
                if pkg == "cli-core" && filter.contains("yaml_derives_auto_form_fields"))),
        "core auto-form derivation scenario missing"
    );
    assert!(
        found.iter().any(|s| matches!(&s.kind,
            Kind::Unit { pkg, filter, .. }
                if pkg == "cli" && filter.contains("unified_form_renders_all_fields_at_once"))),
        "TUI unified form scenario missing"
    );
}
