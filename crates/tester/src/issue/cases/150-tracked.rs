//! Issue #150 — https://github.com/HFunction2013/terminal_chat/issues/150
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_150_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #150 scenarios table must be present");
}
