//! Issue #157 — https://github.com/HFunction2013/terminal_chat/issues/157
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_157_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #157 scenarios table must be present");
}
