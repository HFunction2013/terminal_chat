//! Issue #229 — https://github.com/HFunction2013/terminal_chat/issues/229
//!
//! The GUI `N [count]` badge is right-aligned and clicking it opens the
//! notification bar.

#[test]
fn notification_badge_alignment_is_tracked() {
    use crate::issue::scenarios::{self, Kind};

    let table = scenarios::all();
    let found: Vec<_> = table.iter().filter(|s| s.issue == 229).collect();
    assert!(!found.is_empty(), "issue #229 must stay in the scenario table");
    assert!(found.iter().any(|s| matches!(&s.kind,
        Kind::Unit { pkg, filter, .. }
            if pkg == "cli" && filter.contains("notification_badge_is_right_aligned"))));
}
