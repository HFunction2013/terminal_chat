//! Issue #184 — https://github.com/HFunction2013/terminal_chat/issues/184
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_184_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #184 scenarios table must be present");
}
