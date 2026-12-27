//! Issue #238 — https://github.com/HFunction2013/terminal_chat/issues/238
//!
//! Folder-split YAML/TOML configuration with recursive auto-merge.

#[test]
fn large_configs_are_split_and_loader_exists() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(root.join("crates/tc-config/src/lib.rs").exists());
    assert!(!root.join("crates/plugins/cli-standard/commands.yaml").exists());
    assert!(root.join("crates/plugins/cli-standard/commands").is_dir());
    assert!(!root.join("crates/plugins/cli-standard/translations.toml").exists());
    assert!(root.join("crates/plugins/cli-standard/translations").is_dir());
    assert!(!root.join("crates/tester/src/issue/scenarios.yaml").exists());
    assert!(root.join("crates/tester/src/issue/scenarios").is_dir());
}
