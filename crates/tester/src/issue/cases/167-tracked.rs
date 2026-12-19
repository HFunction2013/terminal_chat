//! Issue #167 — https://github.com/HFunction2013/terminal_chat/issues/167
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_167_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #167 scenarios table must be present");
}
