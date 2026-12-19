//! Issue #182 — https://github.com/HFunction2013/terminal_chat/issues/182
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_182_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #182 scenarios table must be present");
}
