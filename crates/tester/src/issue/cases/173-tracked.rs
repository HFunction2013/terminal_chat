//! Issue #173 — https://github.com/HFunction2013/terminal_chat/issues/173
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_173_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #173 scenarios table must be present");
}
