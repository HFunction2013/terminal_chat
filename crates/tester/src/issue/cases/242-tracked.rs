//! Issue #242 — https://github.com/HFunction2013/terminal_chat/issues/242
//!
//! Runtime data under `.terminal_chat/` must never be committed.

#[test]
fn terminal_chat_data_dir_is_ignored() {
    let ignore = include_str!("../../../../../.gitignore");
    assert!(ignore.lines().any(|line| line.trim() == ".terminal_chat/"));
}
