//! Issue #179 — https://github.com/HFunction2013/terminal_chat/issues/179
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_179_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #179 scenarios table must be present");
}
