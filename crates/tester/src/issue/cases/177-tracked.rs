//! Issue #177 — https://github.com/HFunction2013/terminal_chat/issues/177
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_177_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #177 scenarios table must be present");
}
