//! Issue #149 — https://github.com/HFunction2013/terminal_chat/issues/149
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_149_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #149 scenarios table must be present");
}
