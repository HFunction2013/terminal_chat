//! translation-srv: user translation dictionaries for the terminal server (#180).
//!
//! Loads `<server data dir>/translations/*.toml` at startup and reports every
//! row through the `register_i18n_entry` hook of srv-core. srv-standard asks
//! srv-core for a runtime override before falling back to its compiled
//! dictionary, so an operator can replace built-in server messages without
//! rebuilding the plugin.

use libloading::{Library, Symbol};
use safer_ffi::ffi_export;
use safer_ffi::option::TaggedOption;
use safer_ffi::prelude::*;
use serde::Deserialize;
use srv_core_types::RegisterI18nEntryFn;
use srv_core_types::Result as SrvResult;
use srv_core_types::plugins::{SrvHostMetadata, SrvPluginMetadata, SrvPluginResult};
use std::path::PathBuf;
use std::sync::OnceLock;

static METADATA: std::sync::LazyLock<SrvPluginMetadata> =
    std::sync::LazyLock::new(|| SrvPluginMetadata {
        name: "translation-srv".into(),
        dylib_name: "translation_srv".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        author: option_env!("CARGO_PKG_AUTHORS").unwrap_or("").into(),
        description: "user translation dictionaries that override built-in server text".into(),
        homepage: "".into(),
        license: option_env!("CARGO_PKG_LICENSE").unwrap_or("UNLICENSED").into(),
        min_host_version: TaggedOption::Some("0.1.0".into()),
        max_host_version: TaggedOption::None,
    });

static LIB: OnceLock<Library> = OnceLock::new();

/// One dictionary row.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
struct Entry {
    key: String,
    #[serde(default)]
    en: String,
    #[serde(default)]
    zh: String,
    #[serde(default)]
    zh_tw: String,
    #[serde(default)]
    ja: String,
}

#[derive(Debug, Default, Deserialize)]
struct DictFile {
    #[serde(default)]
    entry: Vec<Entry>,
}

/// Directory scanned for dictionaries.
fn dict_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("TC_TRANSLATIONS_DIR")
        && !dir.is_empty()
    {
        return PathBuf::from(dir);
    }
    tc_common::server_data_dir().join("translations")
}

fn parse_dict(text: &str) -> Result<Vec<Entry>, String> {
    let file: DictFile = toml::from_str(text).map_err(|e| e.to_string())?;
    if let Some(bad) = file.entry.iter().find(|e| e.key.trim().is_empty()) {
        return Err(format!("dictionary row without a key: {bad:?}"));
    }
    Ok(file.entry)
}

/// Load every dictionary and report the rows to srv-core; returns the row count.
fn reload(lib: &'static Library) -> Result<usize, String> {
    let symbol: Symbol<RegisterI18nEntryFn> =
        unsafe { lib.get(b"register_i18n_entry\0") }.map_err(|e| e.to_string())?;

    let mut paths: Vec<PathBuf> = std::fs::read_dir(dict_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("toml"))
        .collect();
    paths.sort();

    let mut count = 0;
    for path in paths {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{name}: {e}"))?;
        let rows = parse_dict(&text).map_err(|e| format!("{name}: {e}"))?;
        for row in rows {
            let code = symbol(
                &safer_ffi::String::from(&*METADATA.name),
                &safer_ffi::String::from(row.key.as_str()),
                &safer_ffi::String::from(row.en.as_str()),
                &safer_ffi::String::from(row.zh.as_str()),
                &safer_ffi::String::from(row.zh_tw.as_str()),
                &safer_ffi::String::from(row.ja.as_str()),
            );
            if code.code != 0 {
                return Err(format!("{}: {}", row.key, &*code.message));
            }
            count += 1;
        }
    }
    Ok(count)
}

#[ffi_export]
pub fn get_plugin_metadata(out: Out<'_, SrvPluginMetadata>) -> SrvResult {
    out.write(METADATA.clone());
    SrvResult::success()
}

#[ffi_export]
pub fn on_init_plugin(h_meta: SrvHostMetadata) -> SrvPluginResult {
    let lib = LIB.get_or_init(|| unsafe {
        Library::new(&*h_meta.srv_core_path).expect("Failed to load srv-core")
    });
    match reload(lib) {
        Ok(count) => SrvPluginResult {
            success: true.into(),
            exit_code: 0,
            msg: TaggedOption::Some(format!("loaded {count} translation row(s)").into()),
        },
        Err(err) => SrvPluginResult {
            success: false.into(),
            exit_code: 1,
            msg: TaggedOption::Some(err.into()),
        },
    }
}

#[ffi_export]
pub fn on_shutdown_plugin() -> SrvPluginResult {
    SrvPluginResult { success: true.into(), exit_code: 0, msg: TaggedOption::None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_dict_reads_rows_and_rejects_empty_keys() {
        let rows =
            parse_dict("[[entry]]\nkey = \"srv.fs.lock_ok\"\nen = \"locked\"\nzh = \"已加锁\"\n")
                .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].zh, "已加锁");
        assert_eq!(rows[0].ja, "");
        assert!(parse_dict("[[entry]]\nkey = \"\"\n").is_err());
        assert!(parse_dict("= broken").is_err());
    }
}
