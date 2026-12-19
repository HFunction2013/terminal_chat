//! Runtime translation overrides reported by server plugins (#180).
//!
//! The compiled dictionaries in `srv-standard` stay authoritative, but a
//! translation plugin can report extra entries (or override existing keys) at
//! init time. Entries are keyed by message id; the last writer wins, so a user
//! dictionary loaded by `translation-srv` overrides built-in text.

use hook_macro::register_hook;
use safer_ffi::ffi_export;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

use srv_core_types::Result;

struct Entry {
    #[allow(dead_code)]
    owner: String,
    en: String,
    zh: String,
    zh_tw: String,
    ja: String,
}

static DICT: LazyLock<Mutex<HashMap<String, Entry>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Clone, Copy)]
enum Lang {
    En,
    ZhCn,
    ZhTw,
    Ja,
}

fn detect_lang() -> Lang {
    let raw = std::env::var("LANGUAGE")
        .or_else(|_| std::env::var("TC_LANG"))
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default()
        .to_ascii_lowercase();
    if raw.starts_with("ja") {
        Lang::Ja
    } else if raw.contains("zh-tw") || raw.contains("zh-hant") || raw.contains("zh-hk") {
        Lang::ZhTw
    } else if raw.starts_with("zh") {
        Lang::ZhCn
    } else {
        Lang::En
    }
}

fn pick<'a>(en: &'a str, candidates: &[&'a str]) -> &'a str {
    candidates.iter().copied().find(|c| !c.is_empty()).unwrap_or(en)
}

/// Report one translation entry; `owner` is the reporting plugin name.
#[register_hook]
fn register_i18n_entry(
    owner: &safer_ffi::String,
    key: &safer_ffi::String,
    en: &safer_ffi::String,
    zh: &safer_ffi::String,
    zh_tw: &safer_ffi::String,
    ja: &safer_ffi::String,
) -> Result {
    let mut dict = DICT.lock().unwrap();
    dict.insert(
        key.to_string(),
        Entry {
            owner: if owner.is_empty() { "host".to_string() } else { owner.to_string() },
            en: en.to_string(),
            zh: zh.to_string(),
            zh_tw: zh_tw.to_string(),
            ja: ja.to_string(),
        },
    );
    Result::success()
}

/// Translated override for `key`, or an empty string when nothing was reported.
#[ffi_export]
pub fn tc_srv_translate(key: &safer_ffi::String) -> safer_ffi::String {
    let lang = detect_lang();
    let dict = DICT.lock().unwrap();
    let Some(entry) = dict.get(&**key) else {
        return safer_ffi::String::from("");
    };
    let text = match lang {
        Lang::En => entry.en.as_str(),
        Lang::ZhCn => pick(&entry.en, &[&entry.zh]),
        Lang::ZhTw => pick(&entry.en, &[&entry.zh_tw, &entry.zh]),
        Lang::Ja => pick(&entry.en, &[&entry.ja, &entry.zh_tw, &entry.zh]),
    };
    safer_ffi::String::from(text)
}

/// Drop every entry reported by `owner`.
pub(crate) fn unregister_by_owner(owner: &str) {
    DICT.lock().unwrap().retain(|_, e| e.owner != owner);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn override_roundtrip_and_owner_cleanup() {
        let mut dict = DICT.lock().unwrap();
        dict.insert(
            "srv.test.key".to_string(),
            Entry {
                owner: "translation-srv".to_string(),
                en: "hello".to_string(),
                zh: "你好".to_string(),
                zh_tw: String::new(),
                ja: String::new(),
            },
        );
        drop(dict);
        assert_eq!(&*tc_srv_translate(&"srv.test.key".into()), "hello");
        assert_eq!(&*tc_srv_translate(&"srv.missing.key".into()), "");
        unregister_by_owner("translation-srv");
        assert_eq!(&*tc_srv_translate(&"srv.test.key".into()), "");
    }
}
