//! Issue #232 — https://github.com/HFunction2013/terminal_chat/issues/232
//!
//! Up/Down completion activation and cycling in the prompt and form dialogs.

#[test]
fn up_down_completion_cycling_is_tracked() {
    use crate::issue::scenarios::{self, Kind};

    let table = scenarios::all();
    let found: Vec<_> = table.iter().filter(|s| s.issue == 232).collect();
    assert!(!found.is_empty(), "issue #232 must stay in the scenario table");
    for (pkg, filter) in [
        ("cli", "arrow_keys_activate_and_cycle_prompt_completions"),
        ("cli", "arrow_keys_activate_and_cycle_form_completions"),
        ("cli", "arrow_keys_activate_and_cycle_prompt_completions_in_gui"),
        ("cli", "arrow_keys_activate_and_cycle_form_completions_in_gui"),
    ] {
        assert!(
            found.iter().any(|s| matches!(&s.kind,
                Kind::Unit { pkg: p, filter: f, .. } if p == pkg && f.contains(filter))),
            "missing scenario for {filter}"
        );
    }
}
