//! Issue #169 — https://github.com/HFunction2013/terminal_chat/issues/169
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_169_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #169 scenarios table must be present");
}
