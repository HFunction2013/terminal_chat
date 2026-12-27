//! Issue #235 — https://github.com/HFunction2013/terminal_chat/issues/235
//!
//! srv PORTABLE resolution and hook macro export verification.

#[test]
fn hook_export_checker_covers_both_cores() {
    let script = include_str!("../../../../../scripts/check_hook_exports.py");
    assert!(script.contains("cli-core"));
    assert!(script.contains("srv-core"));
    assert!(script.contains("register_hook"));
}
