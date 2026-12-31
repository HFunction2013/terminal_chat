//! Issue #240 — https://github.com/HFunction2013/terminal_chat/issues/240
//!
//! CI must execute every tester issue scenario on all three platforms.

#[test]
fn ci_runs_the_complete_tester_issue_suite_on_all_platforms() {
    let ci = include_str!("../../../../../.github/workflows/ci.yml");
    assert!(
        ci.contains("cargo run -p tester --locked -- issue run -k"),
        "CI must execute the complete tester issue suite"
    );
    for os in [
        "ubuntu-latest",
        "ubuntu-24.04-arm",
        "macos-15",
        "macos-15-intel",
        "windows-latest",
        "windows-11-arm",
    ] {
        assert!(ci.contains(os), "CI matrix must include {os}");
    }
}
