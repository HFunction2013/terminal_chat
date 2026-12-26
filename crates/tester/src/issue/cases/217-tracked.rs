//! Issue #217 — https://github.com/HFunction2013/terminal_chat/issues/217
//!
//! Root security policy and contributor guide are present and linked from README.

#[test]
fn security_and_contributing_docs_are_complete() {
    let security = include_str!("../../../../../SECURITY.md");
    assert!(security.contains("## Reporting a vulnerability"));
    assert!(security.contains("private vulnerability reporting"));
    assert!(security.contains("## Supported versions"));

    let contributing = include_str!("../../../../../CONTRIBUTING.md");
    assert!(contributing.contains("## Development setup"));
    assert!(contributing.contains("cargo fmt --all -- --check"));
    assert!(contributing.contains("python3 scripts/validate_schemas.py"));
    assert!(contributing.contains("SECURITY.md"));
    assert!(contributing.contains("MIT License"));

    let readme = include_str!("../../../../../README.md");
    assert!(readme.contains("[CONTRIBUTING.md](CONTRIBUTING.md)"));
    assert!(readme.contains("[SECURITY.md](SECURITY.md)"));
}
