//! Issue #151 — https://github.com/HFunction2013/terminal_chat/issues/151
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_151_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #151 scenarios table must be present");
}
