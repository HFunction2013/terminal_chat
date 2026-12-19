//! Issue #183 — https://github.com/HFunction2013/terminal_chat/issues/183
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_183_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #183 scenarios table must be present");
}
