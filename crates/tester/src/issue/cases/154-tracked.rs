//! Issue #154 — https://github.com/HFunction2013/terminal_chat/issues/154
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_154_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #154 scenarios table must be present");
}
