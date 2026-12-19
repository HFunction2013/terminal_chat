//! Issue #186 — https://github.com/HFunction2013/terminal_chat/issues/186
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_186_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #186 scenarios table must be present");
}
