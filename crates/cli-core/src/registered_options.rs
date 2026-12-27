//! 已注册选项（registered options）注册表。
//!
//! 插件在初始化阶段通过 `register_option` 登记自己接受的选项 key；
//! `set`/`setg` 写入前用 `option_is_registered` 校验，未注册 key 被拒绝；
//! `get_registered_options` 供 TUI / REPL 做选项 key 补全，
//! `get_option_values` 供选项值位置做静态枚举补全。
//!
//! key 统一按大写归一化存储与比较，注册与查询大小写不敏感。

use ::safer_ffi::prelude::*;
use cli_core_types::Result;
use hook_macro::register_hook;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

/// 选项取值类别：自由文本 / 语言码 / 是否 / 静态列表。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ValueKind {
    /// 自由格式选项（如 SERVER / EDITOR），值位置不做静态补全。
    Free,
    /// 界面语言码：`en-us` / `zh-cn` / `zh-tw` / `ja-jp`（都是 xx-xx 形式）。
    Language,
    /// 布尔是否：`yes` / `no`。
    YesNo,
    /// 插件声明的静态取值列表。
    List,
}

/// 注册表条目：归属插件名（内置/遗留为空串）+ 取值类别、静态取值与可读说明。
struct Entry {
    owner: String,
    kind: ValueKind,
    values: Vec<String>,
    description: String,
}

/// 内置选项种子：不归属任何插件，插件卸载时保留。
fn builtin_seeds() -> HashMap<String, Entry> {
    let mut map = HashMap::new();
    map.insert(
        "LANGUAGE".to_string(),
        Entry {
            owner: String::new(),
            kind: ValueKind::Language,
            values: Vec::new(),
            description: "Interface language code".to_string(),
        },
    );
    map.insert(
        "PREFER_COMMAND_LINE".to_string(),
        Entry {
            owner: String::new(),
            kind: ValueKind::YesNo,
            values: Vec::new(),
            description: "Prefer command-line entry over parameter forms".to_string(),
        },
    );
    map.insert(
        "PREFER_NAKED_COMMANDS".to_string(),
        Entry {
            owner: String::new(),
            kind: ValueKind::YesNo,
            values: Vec::new(),
            description: "Treat bare input as a command while '/' remains a command marker; '-' marks a literal message".to_string(),
        },
    );
    map.insert(
        "PREFER_EXTERNAL_EDITOR".to_string(),
        Entry {
            owner: String::new(),
            kind: ValueKind::YesNo,
            values: Vec::new(),
            description: "Use the external editor instead of a scrollable multi-line form"
                .to_string(),
        },
    );
    map
}

static REGISTRY: LazyLock<Mutex<HashMap<String, Entry>>> =
    LazyLock::new(|| Mutex::new(builtin_seeds()));

/// 归一化选项 key：去首尾空白并转大写。
fn normalize(key: &str) -> String {
    key.trim().to_uppercase()
}

/// 把类别名映射为 [`ValueKind`]；未识别类别落入自由格式。
fn parse_kind(raw: &str) -> ValueKind {
    match raw.trim().to_uppercase().as_str() {
        "LANGUAGE" => ValueKind::Language,
        "YESNO" | "YES_NO" | "BOOL" | "BOOLEAN" => ValueKind::YesNo,
        "LIST" | "ENUM" | "STATIC" | "CHOICES" => ValueKind::List,
        _ => ValueKind::Free,
    }
}

/// 各类别的静态候选值。
fn kind_candidates(kind: ValueKind, values: &[String]) -> Vec<String> {
    match kind {
        ValueKind::Language => {
            vec!["en-us", "zh-cn", "zh-tw", "ja-jp"].into_iter().map(str::to_string).collect()
        }
        ValueKind::YesNo => vec!["yes", "no"].into_iter().map(str::to_string).collect(),
        ValueKind::List => values.to_vec(),
        ValueKind::Free => Vec::new(),
    }
}

/// 登记一个可接受的选项 key（重复登记幂等）。归属取当前初始化插件上下文。
/// 已存在的类别与静态取值保留，仅刷新归属；非空说明覆盖旧说明。
#[register_hook]
fn register_option(key: &safer_ffi::String, description: &safer_ffi::String) -> Result {
    let owner = crate::plugins::current_owner().unwrap_or_default();
    let description = description.to_string();
    let mut map = REGISTRY.lock().unwrap();
    let normalized = normalize(&key.to_string());
    match map.get_mut(&normalized) {
        Some(entry) => {
            entry.owner = owner;
            if !description.is_empty() {
                entry.description = description;
            }
        }
        None => {
            map.insert(
                normalized,
                Entry { owner, kind: ValueKind::Free, values: Vec::new(), description },
            );
        }
    }
    Result::success()
}

/// 为已登记（或新登记）的选项声明静态取值类别与候选值。
///
/// `kind`：`LANGUAGE` / `YESNO` / `LIST`；`values` 为逗号分隔候选，仅 `LIST` 使用。
#[register_hook]
fn register_option_enum(
    key: &safer_ffi::String,
    kind: &safer_ffi::String,
    values: &safer_ffi::String,
) -> Result {
    let owner = crate::plugins::current_owner().unwrap_or_default();
    let parsed = parse_kind(&kind.to_string());
    let list: Vec<String> =
        values.split(',').map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).collect();
    let mut map = REGISTRY.lock().unwrap();
    let normalized = normalize(&key.to_string());
    match map.get_mut(&normalized) {
        Some(entry) => {
            entry.owner = owner;
            entry.kind = parsed;
            entry.values = list;
        }
        None => {
            map.insert(
                normalized,
                Entry { owner, kind: parsed, values: list, description: String::new() },
            );
        }
    }
    Result::success()
}

/// 移除归属为 `owner` 的全部选项 key（卸载插件时调用）；内置种子保留。
pub(crate) fn unregister_by_owner(owner: &str) {
    REGISTRY.lock().unwrap().retain(|_, e| e.owner.is_empty() || e.owner != owner);
}

/// 清空全部已注册选项（清空插件时调用）。
pub(crate) fn clear_all() {
    *REGISTRY.lock().unwrap() = builtin_seeds();
}

/// 内部判定（不经 FFI）：选项 key 是否已登记。行内 `option=value` 前缀校验用。
pub(crate) fn is_registered(key: &str) -> bool {
    REGISTRY.lock().unwrap().contains_key(&normalize(key))
}

/// 判断选项 key 是否已注册（成功=已注册，错误=未注册）。
#[register_hook]
fn option_is_registered(key: &safer_ffi::String) -> Result {
    let map = REGISTRY.lock().unwrap();
    if map.contains_key(&normalize(&key.to_string())) {
        Result::success()
    } else {
        Result::error("option not registered")
    }
}

/// 列出全部已注册选项 key（供补全）。
#[register_hook]
fn get_registered_options(out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result {
    let map = REGISTRY.lock().unwrap();
    let mut keys: Vec<String> = map.iter().map(|(k, _)| k.clone()).collect();
    keys.sort();
    let vec: safer_ffi::vec::Vec<safer_ffi::String> =
        keys.into_iter().map(|k| k.into()).collect::<Vec<_>>().into();
    out.write(vec);
    Result::success()
}

/// 列出全部已注册选项的归属与说明，每行 `key|owner|description`（供 `show options`）。
#[register_hook]
fn get_registered_options_detailed(out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result {
    let map = REGISTRY.lock().unwrap();
    let mut rows: Vec<String> =
        map.iter().map(|(k, e)| format!("{}|{}|{}", k, e.owner, e.description)).collect();
    rows.sort();
    let vec: safer_ffi::vec::Vec<safer_ffi::String> =
        rows.into_iter().map(|r| r.into()).collect::<Vec<_>>().into();
    out.write(vec);
    Result::success()
}

/// 查询某选项 key 的静态取值候选（供值位置补全）；自由格式返回空。
#[register_hook]
fn get_option_values(
    key: &safer_ffi::String,
    out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
) -> Result {
    let map = REGISTRY.lock().unwrap();
    let candidates = match map.get(&normalize(&key.to_string())) {
        Some(entry) => kind_candidates(entry.kind, &entry.values),
        None => Vec::new(),
    };
    let vec: safer_ffi::vec::Vec<safer_ffi::String> =
        candidates.into_iter().map(|v| v.into()).collect::<Vec<_>>().into();
    out.write(vec);
    Result::success()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::ManuallyDrop;

    fn read_values(buf: &ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>>) -> Vec<String> {
        buf.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn register_and_lookup_normalizes_uppercase() {
        unsafe {
            let _ = register_option(&"  test_option_reg  ".into(), &"normalized option".into());
            assert_eq!(option_is_registered(&"TEST_OPTION_REG".into()).code, 0);
            assert_eq!(option_is_registered(&"test_option_reg".into()).code, 0);
        }
    }

    #[test]
    fn unregistered_key_lookup_fails() {
        unsafe {
            assert_ne!(option_is_registered(&"DEFINITELY_NOT_REGISTERED_XYZ".into()).code, 0);
        }
    }

    #[test]
    fn registered_options_list_contains_registered_key() {
        unsafe {
            let _ = register_option(&"TEST_OPTION_LIST".into(), &"listed option".into());
            let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
                ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
            let _ = get_registered_options(Out::from(&mut buf));
            let keys: Vec<String> = read_values(&mut buf);
            assert!(keys.iter().any(|k| k == "TEST_OPTION_LIST"));
        }
    }

    #[test]
    fn unregister_by_owner_removes_only_owner_entries() {
        unsafe {
            crate::plugins::set_current_owner(Some("plug-a".to_string()));
            let _ = register_option(&"OWNER_OPT_A".into(), &"owner A option".into());
            crate::plugins::set_current_owner(Some("plug-b".to_string()));
            let _ = register_option(&"OWNER_OPT_B".into(), &"owner B option".into());
            crate::plugins::set_current_owner(None);

            unregister_by_owner("plug-a");
            assert_ne!(option_is_registered(&"OWNER_OPT_A".into()).code, 0);
            assert_eq!(option_is_registered(&"OWNER_OPT_B".into()).code, 0);
            unregister_by_owner("plug-b");
            assert_ne!(option_is_registered(&"OWNER_OPT_B".into()).code, 0);
        }
    }

    #[test]
    fn builtin_language_and_yesno_seeds_have_static_values() {
        unsafe {
            let mut lang: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
                ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
            let _ = get_option_values(&"LANGUAGE".into(), Out::from(&mut lang));
            assert_eq!(read_values(&mut lang), vec!["en-us", "zh-cn", "zh-tw", "ja-jp"]);

            let mut yesno: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
                ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
            let _ = get_option_values(&"prefer_command_line".into(), Out::from(&mut yesno));
            assert_eq!(read_values(&mut yesno), vec!["yes", "no"]);
        }
    }

    #[test]
    fn register_option_enum_declares_static_list() {
        unsafe {
            let _ = register_option_enum(
                &"TEST_ENUM".into(),
                &"LIST".into(),
                &"alpha, beta ,gamma".into(),
            );
            let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
                ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
            let _ = get_option_values(&"TEST_ENUM".into(), Out::from(&mut buf));
            assert_eq!(read_values(&mut buf), vec!["alpha", "beta", "gamma"]);
            assert_eq!(option_is_registered(&"TEST_ENUM".into()).code, 0);
        }
    }

    #[test]
    fn free_form_option_has_no_static_values() {
        unsafe {
            let _ = register_option(&"TEST_FREE".into(), &"free form option".into());
            let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
                ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
            let _ = get_option_values(&"TEST_FREE".into(), Out::from(&mut buf));
            assert!(read_values(&mut buf).is_empty());
        }
    }

    #[test]
    fn detailed_rows_expose_owner_and_description() {
        unsafe {
            crate::plugins::set_current_owner(Some("plug-d".to_string()));
            let _ = register_option(&"DESC_OPT".into(), &"A described option".into());
            crate::plugins::set_current_owner(None);

            let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
                ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
            let _ = get_registered_options_detailed(Out::from(&mut buf));
            let rows: Vec<String> = read_values(&mut buf);
            let row = rows.iter().find(|r| r.starts_with("DESC_OPT|")).expect("registered option");
            assert_eq!(row, "DESC_OPT|plug-d|A described option");

            // Built-in seeds carry their own description and an empty owner.
            let lang = rows.iter().find(|r| r.starts_with("LANGUAGE|")).expect("builtin seed");
            assert!(lang.ends_with("|Interface language code"));
            assert!(lang.starts_with("LANGUAGE|"));
        }
    }

    #[test]
    fn unregister_keeps_builtin_seeds() {
        unsafe {
            crate::plugins::set_current_owner(Some("plug-c".to_string()));
            let _ = register_option(&"OWNER_OPT_C".into(), &"owner C option".into());
            crate::plugins::set_current_owner(None);
            unregister_by_owner("plug-c");
            assert_eq!(option_is_registered(&"LANGUAGE".into()).code, 0);
            assert_eq!(option_is_registered(&"PREFER_COMMAND_LINE".into()).code, 0);
        }
    }
}
