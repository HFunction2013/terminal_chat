//! Issue #152 — https://github.com/HFunction2013/terminal_chat/issues/152
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_152_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #152 scenarios table must be present");
}
