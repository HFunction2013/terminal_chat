//! Issue #175 — https://github.com/HFunction2013/terminal_chat/issues/175
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_175_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #175 scenarios table must be present");
}
