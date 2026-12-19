//! Issue #172 — https://github.com/HFunction2013/terminal_chat/issues/172
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_172_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #172 scenarios table must be present");
}
