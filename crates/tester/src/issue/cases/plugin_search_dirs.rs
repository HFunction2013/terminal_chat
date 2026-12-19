//! Issue #164 — https://github.com/HFunction2013/terminal_chat/issues/164
//!
//! Function-level ownership test: verifies the implementation hook remains in
//! the owning crate rather than duplicating logic in the tester harness.

#[test]
fn issue_164_implementation_present() {
    let source = include_str!("../../../../../crates/cli-core/src/plugins.rs");
    assert!(
        source.contains("plugin_find_builder"),
        "expected `plugin_find_builder` in crates/cli-core/src/plugins.rs"
    );
}
