//! Issue #216 — https://github.com/HFunction2013/terminal_chat/issues/216
//!
//! Release workflow includes a native Linux ARM64 build target and docs match.

#[test]
fn release_workflow_builds_linux_arm64() {
    let workflow = include_str!("../../../../../.github/workflows/release.yml");
    assert!(workflow.contains("os: ubuntu-24.04-arm"));
    assert!(workflow.contains("arch: aarch64"));
    assert!(workflow.contains("artifact_os: linux"));
    assert!(workflow.contains("artifact_arch: arm64"));
    assert!(workflow.contains("libwayland-dev"));
    assert!(workflow.contains("Install GUI system dependencies (Linux)"));

    let docs = include_str!("../../../../../docs/client/contributor/workflow.md");
    assert!(docs.contains("Linux x86_64 on `ubuntu-latest`"));
    assert!(docs.contains("Linux arm64 on `ubuntu-24.04-arm`"));
}
