//! Issue #163 — https://github.com/HFunction2013/terminal_chat/issues/163
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_163_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #163 scenarios table must be present");
}
