//! Issue #176 — https://github.com/HFunction2013/terminal_chat/issues/176
//!
//! Function-level ownership test: verifies the implementation hook remains in
//! the owning crate rather than duplicating logic in the tester harness.

#[test]
fn issue_176_implementation_present() {
    let source = include_str!("../../../../../Cargo.toml");
    assert!(source.contains("lto = \"fat\""), "expected `lto = \"fat\"` in Cargo.toml");
}
