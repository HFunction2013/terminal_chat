//! Issue #155 — https://github.com/HFunction2013/terminal_chat/issues/155
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_155_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #155 scenarios table must be present");
}
