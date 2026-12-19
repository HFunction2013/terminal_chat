//! Issue #161 — https://github.com/HFunction2013/terminal_chat/issues/161
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_161_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #161 scenarios table must be present");
}
