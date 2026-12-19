//! Issue #181 — https://github.com/HFunction2013/terminal_chat/issues/181
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_181_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #181 scenarios table must be present");
}
