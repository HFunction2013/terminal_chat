//! Issue #156 — https://github.com/HFunction2013/terminal_chat/issues/156
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_156_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #156 scenarios table must be present");
}
