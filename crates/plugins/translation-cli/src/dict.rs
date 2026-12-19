//! Dictionary files handled by the `translation` commands (#180).
//!
//! A dictionary is a TOML file with an array of `[[entry]]` tables:
//!
//! ```toml
//! [[entry]]
//! key = "cli.msg.help"
//! en = "Type /help"
//! zh = "输入 /help"
//! ```
//!
//! Files live in `<data dir>/translations/*.toml`, and a single
//! `<data dir>/translations.toml` is accepted as well (it wins over the
//! directory because it loads last). `TC_TRANSLATIONS_DIR` overrides the
//! directory location and disables the single-file shortcut. Loading reports every row to the host dictionary,
//! where a user row replaces the built-in text for the same key.

use anyhow::{Context, Result};
use cli_core_macros::load_core_symbols;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

/// One dictionary row.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) key: String,
    #[serde(default)]
    pub(crate) en: String,
    #[serde(default)]
    pub(crate) zh: String,
    #[serde(default)]
    pub(crate) zh_tw: String,
    #[serde(default)]
    pub(crate) ja: String,
}

#[derive(Debug, Default, Deserialize)]
struct DictFile {
    #[serde(default)]
    entry: Vec<Entry>,
}

/// What the last load did; also what `translation list` prints.
#[derive(Debug, Clone, Default)]
pub(crate) struct Snapshot {
    pub(crate) files: Vec<(String, usize)>,
    pub(crate) total: usize,
    pub(crate) error: Option<String>,
}

static SNAPSHOT: LazyLock<Mutex<Snapshot>> = LazyLock::new(|| Mutex::new(Snapshot::default()));

pub(crate) fn snapshot() -> Snapshot {
    SNAPSHOT.lock().unwrap().clone()
}

/// Directory scanned for dictionaries.
pub(crate) fn dict_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("TC_TRANSLATIONS_DIR")
        && !dir.is_empty()
    {
        return PathBuf::from(dir);
    }
    tc_common::workspace_state_dir().join("translations")
}

/// Parse one dictionary file.
pub(crate) fn parse_dict(text: &str) -> Result<Vec<Entry>> {
    let file: DictFile = toml::from_str(text).context("invalid dictionary")?;
    let mut rows = Vec::with_capacity(file.entry.len());
    for row in file.entry {
        if row.key.trim().is_empty() {
            anyhow::bail!("dictionary row without a key");
        }
        rows.push(row);
    }
    Ok(rows)
}

/// The optional single-file dictionary, `<data dir>/translations.toml`.
///
/// `TC_TRANSLATIONS_DIR` pins one directory, so the shortcut is off there.
pub(crate) fn single_file() -> Option<PathBuf> {
    if std::env::var("TC_TRANSLATIONS_DIR").is_ok_and(|d| !d.is_empty()) {
        return None;
    }
    let path = tc_common::workspace_state_dir().join("translations.toml");
    path.is_file().then_some(path)
}

fn dictionary_paths(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("toml"))
        .collect();
    paths.sort();
    paths
}

/// Directory dictionaries in name order, then the single file last so it wins.
fn all_paths() -> Vec<PathBuf> {
    let mut paths = dictionary_paths(&dict_dir());
    paths.extend(single_file());
    paths
}

/// Load every dictionary and report the rows to the host dictionary.
pub(crate) fn reload() -> Snapshot {
    let mut snap = Snapshot::default();
    let mut rows = Vec::new();

    for path in all_paths() {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        match std::fs::read_to_string(&path)
            .map_err(anyhow::Error::from)
            .and_then(|t| parse_dict(&t))
        {
            Ok(parsed) => {
                snap.files.push((name, parsed.len()));
                rows.extend(parsed);
            }
            Err(err) => {
                snap.error.get_or_insert_with(|| format!("{name}: {err}"));
            }
        }
    }

    if let Some(lib) = crate::core_lib() {
        load_core_symbols!(lib, register_i18n_entry);
        for row in &rows {
            let _ = register_i18n_entry(
                &safer_ffi::String::from(row.key.as_str()),
                &safer_ffi::String::from(row.en.as_str()),
                &safer_ffi::String::from(row.zh.as_str()),
                &safer_ffi::String::from(row.zh_tw.as_str()),
                &safer_ffi::String::from(row.ja.as_str()),
            );
        }
    }

    snap.total = rows.len();
    *SNAPSHOT.lock().unwrap() = snap.clone();
    snap
}

/// Every row stored for `key`, in file order.
pub(crate) fn find(key: &str) -> Vec<Entry> {
    let mut hits = Vec::new();
    for path in all_paths() {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let Ok(rows) = parse_dict(&text) else { continue };
        hits.extend(rows.into_iter().filter(|r| r.key == key));
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_dict_reads_entries_and_rejects_empty_keys() {
        let rows = parse_dict(
            r#"
[[entry]]
key = "cli.msg.help"
en = "Type /help"
zh = "输入 /help"
"#,
        )
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].key, "cli.msg.help");
        assert_eq!(rows[0].zh, "输入 /help");
        assert_eq!(rows[0].ja, "");
        assert!(parse_dict("[[entry]]\nkey = \"\"\n").is_err());
        assert!(parse_dict("not toml =").is_err());
    }

    #[test]
    fn single_file_is_skipped_when_the_dir_is_pinned() {
        // SAFETY: single-threaded test body; the variable is restored right after.
        unsafe { std::env::set_var("TC_TRANSLATIONS_DIR", "/tmp/tc-dict-2") };
        assert!(single_file().is_none());
        unsafe { std::env::remove_var("TC_TRANSLATIONS_DIR") };
    }

    #[test]
    fn single_file_sits_next_to_the_directory() {
        unsafe { std::env::remove_var("TC_TRANSLATIONS_DIR") };
        let dir = dict_dir();
        let expected = dir.parent().unwrap().join("translations.toml");
        // Absent file -> None, but the location is the documented one.
        match single_file() {
            Some(p) => assert_eq!(p, expected),
            None => assert!(!expected.exists()),
        }
    }

    #[test]
    fn dict_dir_honours_env_override() {
        // SAFETY: single-threaded test body; the variable is restored right after.
        unsafe { std::env::set_var("TC_TRANSLATIONS_DIR", "/tmp/tc-dict") };
        assert_eq!(dict_dir(), PathBuf::from("/tmp/tc-dict"));
        unsafe { std::env::remove_var("TC_TRANSLATIONS_DIR") };
        assert!(dict_dir().ends_with("translations"));
    }
}
