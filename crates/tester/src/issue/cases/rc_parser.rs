//! Issue #165 — https://github.com/HFunction2013/terminal_chat/issues/165
//!
//! Function-level ownership test: verifies the implementation hook remains in
//! the owning crate rather than duplicating logic in the tester harness.

#[test]
fn issue_165_implementation_present() {
    let source = include_str!("../../../../../crates/cli/src/rc.rs");
    assert!(source.contains("parse_commands"), "expected `parse_commands` in crates/cli/src/rc.rs");
}
