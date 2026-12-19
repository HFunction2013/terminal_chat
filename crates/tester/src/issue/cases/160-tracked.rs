//! Issue #160 — https://github.com/HFunction2013/terminal_chat/issues/160
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_160_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #160 scenarios table must be present");
}
