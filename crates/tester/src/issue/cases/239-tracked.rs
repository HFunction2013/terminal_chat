//! Issue #239 — https://github.com/HFunction2013/terminal_chat/issues/239
//!
//! Dev tools must not rebuild themselves while running; CI covers every platform.

#[test]
fn tester_build_excludes_dev_executables_and_ci_covers_all_platforms() {
    let tester = include_str!("../../../src/main.rs");
    assert!(tester.contains(".arg(\"--exclude\")"));
    assert!(tester.contains(".arg(\"tester\")"));
    assert!(tester.contains(".arg(\"tcmd\")"));
    let ci = include_str!("../../../../../.github/workflows/ci.yml");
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
