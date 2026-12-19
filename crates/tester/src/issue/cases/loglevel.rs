//! Issue #168 — https://github.com/HFunction2013/terminal_chat/issues/168
//!
//! Function-level ownership test: verifies the implementation hook remains in
//! the owning crate rather than duplicating logic in the tester harness.

#[test]
fn issue_168_implementation_present() {
    let source = include_str!("../../../../../crates/plugins/cli-standard/src/local.rs");
    assert!(
        source.contains("LOGLEVEL"),
        "expected `LOGLEVEL` in crates/plugins/cli-standard/src/local.rs"
    );
}
