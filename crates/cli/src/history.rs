//! Command history shared by the REPL, the TUI and the GUI (#192).
//!
//! One plain-text file, one command per line, so it can be read with `cat` and
//! survives crashes without a journal. Everything that shows or records history
//! goes through this module: the front ends differ only in where they keep the
//! in-memory copy for arrow-key recall.

use std::fs;
use std::path::{Path, PathBuf};

/// File name inside the client data directory.
pub(crate) const FILE_NAME: &str = ".tcclihistory";

/// Directory created under the working directory in portable mode; the same
/// name `cli-standard` uses for its profile, so one folder holds the whole state.
const PORTABLE_DIR: &str = "terminal_chat";

/// Oldest entries are dropped once the file grows past this.
pub(crate) const MAX_ENTRIES: usize = 500;

/// `yes`/`on`/`true`/`1` in any case — the spelling the option system accepts.
pub(crate) fn truthy(value: &str) -> bool {
    matches!(value.trim().to_ascii_lowercase().as_str(), "yes" | "on" | "true" | "1")
}

/// Whether `command` is the history builtin itself.
///
/// Those are never recorded: `history` would otherwise list itself, and
/// `history clear` would immediately write a fresh entry back into the file it
/// just deleted.
pub(crate) fn is_history_builtin(command: &str) -> bool {
    let command = command.trim();
    command == "history" || command.starts_with("history ")
}

/// Where the history file lives for this process.
///
/// Precedence, highest first: `TC_HISTORY_FILE` (a full path), `TC_DATA_DIR`,
/// `PORTABLE` (state moves next to the working directory), then the default
/// `~/.terminal_chat`.
pub(crate) fn path(portable: bool) -> PathBuf {
    if let Ok(file) = std::env::var("TC_HISTORY_FILE") {
        if !file.trim().is_empty() {
            return PathBuf::from(file);
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    resolve(portable, tc_common::data_dir(), cwd)
}

/// Pure half of [`path`], so the portable rule can be tested without touching
/// the environment or the working directory.
fn resolve(portable: bool, data_dir: PathBuf, cwd: PathBuf) -> PathBuf {
    if portable { cwd.join(PORTABLE_DIR).join(FILE_NAME) } else { data_dir.join(FILE_NAME) }
}

/// Parse file contents: blank lines dropped, adjacent duplicates collapsed.
///
/// The file is user-editable, so hand-written blank lines and repeated commands
/// must not show up as empty rows or as noise in the `history` listing.
pub(crate) fn parse(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if out.last().map(String::as_str) == Some(line) {
            continue;
        }
        out.push(line.to_string());
    }
    out
}

/// Read the stored commands; a missing or unreadable file is just empty history.
pub(crate) fn load(path: &Path) -> Vec<String> {
    match fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(_) => Vec::new(),
    }
}

/// Record one submitted command.
///
/// Repeating the previous command is a no-op (pressing Enter on the same line
/// twice is not interesting), and the file is rewritten from the capped tail so
/// it never grows without bound.
pub(crate) fn append(path: &Path, command: &str) {
    let command = command.trim();
    if command.is_empty() {
        return;
    }
    let mut lines = load(path);
    if lines.last().map(String::as_str) == Some(command) {
        return;
    }
    lines.push(command.to_string());
    if lines.len() > MAX_ENTRIES {
        let cut = lines.len() - MAX_ENTRIES;
        lines.drain(..cut);
    }
    save(path, &lines);
}

/// Write the whole list, creating the directory if needed.
pub(crate) fn save(path: &Path, lines: &[String]) {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    let _ = fs::write(path, text);
}

/// Forget everything: the file is removed rather than truncated so nothing is
/// left to read on the next launch.
pub(crate) fn clear(path: &Path) {
    let _ = fs::remove_file(path);
}

/// `   1  connect` style rows used by `history` in every front end.
pub(crate) fn numbered(lines: &[String]) -> Vec<String> {
    let width = lines.len().to_string().len().max(3);
    lines
        .iter()
        .enumerate()
        .map(|(i, cmd)| format!("{:>width$}  {cmd}", i + 1, width = width))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tc-history-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        dir.join(FILE_NAME)
    }

    #[test]
    fn truthy_accepts_the_option_spellings() {
        for yes in ["yes", "YES", " on ", "True", "1"] {
            assert!(truthy(yes), "{yes}");
        }
        for no in ["", "no", "off", "false", "0", "portable"] {
            assert!(!truthy(no), "{no}");
        }
    }

    #[test]
    fn resolve_moves_the_file_with_the_profile() {
        let data = PathBuf::from("/home/u/.terminal_chat");
        let cwd = PathBuf::from("/work/app");
        assert_eq!(resolve(false, data.clone(), cwd.clone()), data.join(FILE_NAME));
        assert_eq!(
            resolve(true, data, cwd),
            PathBuf::from("/work/app/terminal_chat/.tcclihistory")
        );
    }

    #[test]
    fn history_builtin_is_not_recorded() {
        for cmd in ["history", "history clear", "  history   list "] {
            assert!(is_history_builtin(cmd), "{cmd}");
        }
        for cmd in ["historyx", "help", "connect history"] {
            assert!(!is_history_builtin(cmd), "{cmd}");
        }
    }

    #[test]
    fn parse_drops_blanks_and_adjacent_duplicates() {
        let lines = parse("connect\n\nconnect\nmsg hi\nmsg hi\n\n history \n");
        assert_eq!(lines, vec!["connect", "msg hi", "history"]);
    }

    #[test]
    fn append_persists_and_skips_repeats() {
        let path = temp("append");
        append(&path, "connect");
        append(&path, "connect");
        append(&path, "  msg hi  ");
        assert_eq!(load(&path), vec!["connect", "msg hi"]);
        // A fresh process sees the same list: that is the whole point.
        assert_eq!(fs::read_to_string(&path).expect("written").lines().count(), 2);
    }

    #[test]
    fn append_keeps_the_newest_entries_only() {
        let path = temp("cap");
        for i in 0..(MAX_ENTRIES + 5) {
            append(&path, &format!("cmd {i}"));
        }
        let lines = load(&path);
        assert_eq!(lines.len(), MAX_ENTRIES);
        assert_eq!(lines.first().map(String::as_str), Some("cmd 5"));
        assert_eq!(lines.last().map(String::as_str), Some("cmd 504"));
    }

    #[test]
    fn clear_removes_the_file_and_load_degrades_to_empty() {
        let path = temp("clear");
        append(&path, "connect");
        clear(&path);
        assert!(!path.exists());
        assert!(load(&path).is_empty());
    }

    #[test]
    fn numbered_rows_align_on_the_widest_index() {
        let lines = vec!["connect".to_string(), "msg hi".to_string()];
        let rows = numbered(&lines);
        assert_eq!(rows[0], "  1  connect");
        assert_eq!(rows[1], "  2  msg hi");
    }
}
