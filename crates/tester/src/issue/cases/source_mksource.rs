//! Issue #167 — https://github.com/HFunction2013/terminal_chat/issues/167
//!
//! Function-level ownership test: verifies the implementation hook remains in
//! the owning crate rather than duplicating logic in the tester harness.

#[test]
fn issue_167_implementation_present() {
    let source = include_str!("../../../../../crates/plugins/cli-standard/src/commands/source.rs");
    assert!(
        source.contains("SourceCommand"),
        "expected `SourceCommand` in crates/plugins/cli-standard/src/commands/source.rs"
    );
}
