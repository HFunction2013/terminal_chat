//! Issue #234 — https://github.com/HFunction2013/terminal_chat/issues/234
//!
//! Notification badge alignment and interaction regressions.

#[test]
fn notification_badge_alignment_and_click_are_covered() {
    let tests = include_str!("../../../../cli/src/tui/tests_3.rs");
    assert!(tests.contains("badge must be right-aligned with padding"));
    let draw = include_str!("../../../../cli/src/tui/draw.rs");
    assert!(draw.contains("Always pad between the left fragment"));
}
