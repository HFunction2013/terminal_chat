//! Issue #166 — https://github.com/HFunction2013/terminal_chat/issues/166
//!
//! Function-level ownership test: verifies the implementation hook remains in
//! the owning crate rather than duplicating logic in the tester harness.

#[test]
fn issue_166_implementation_present() {
    let source = include_str!("../../../../../crates/plugins/cli-standard/src/local.rs");
    assert!(
        source.contains("portable_enabled"),
        "expected `portable_enabled` in crates/plugins/cli-standard/src/local.rs"
    );
}
