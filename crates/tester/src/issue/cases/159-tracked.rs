//! Issue #159 — https://github.com/HFunction2013/terminal_chat/issues/159
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_159_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #159 scenarios table must be present");
}
