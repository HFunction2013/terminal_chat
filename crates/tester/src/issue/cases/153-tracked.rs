//! Issue #153 — https://github.com/HFunction2013/terminal_chat/issues/153
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_153_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #153 scenarios table must be present");
}
