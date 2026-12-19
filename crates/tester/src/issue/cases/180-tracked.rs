//! Issue #180 — https://github.com/HFunction2013/terminal_chat/issues/180
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_180_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #180 scenarios table must be present");
}
