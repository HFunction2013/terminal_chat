//! Issue #170 — https://github.com/HFunction2013/terminal_chat/issues/170
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_170_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #170 scenarios table must be present");
}
