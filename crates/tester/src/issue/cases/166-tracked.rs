//! Issue #166 — https://github.com/HFunction2013/terminal_chat/issues/166
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_166_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #166 scenarios table must be present");
}
