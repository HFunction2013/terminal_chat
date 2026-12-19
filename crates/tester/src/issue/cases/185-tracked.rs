//! Issue #185 — https://github.com/HFunction2013/terminal_chat/issues/185
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_185_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #185 scenarios table must be present");
}
