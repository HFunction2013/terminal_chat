//! Issue #178 — https://github.com/HFunction2013/terminal_chat/issues/178
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_178_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #178 scenarios table must be present");
}
