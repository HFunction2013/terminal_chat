//! Issue #158 — https://github.com/HFunction2013/terminal_chat/issues/158
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_158_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #158 scenarios table must be present");
}
