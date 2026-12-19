//! Issue #164 — https://github.com/HFunction2013/terminal_chat/issues/164
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_164_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #164 scenarios table must be present");
}
