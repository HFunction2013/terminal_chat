//! Issue #165 — https://github.com/HFunction2013/terminal_chat/issues/165
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_165_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #165 scenarios table must be present");
}
