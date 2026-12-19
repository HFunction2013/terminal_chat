//! Issue #171 — https://github.com/HFunction2013/terminal_chat/issues/171
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_171_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #171 scenarios table must be present");
}
