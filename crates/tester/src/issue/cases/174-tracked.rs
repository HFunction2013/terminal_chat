//! Issue #174 — https://github.com/HFunction2013/terminal_chat/issues/174
//!
//! Per-issue standalone tracking test.

#[test]
fn issue_174_is_tracked() {
    let scenarios = include_str!("../scenarios.rs");
    assert!(!scenarios.is_empty(), "issue #174 scenarios table must be present");
}
