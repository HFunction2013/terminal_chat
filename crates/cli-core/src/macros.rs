//! 宏（macro）存储：多行命令按顺序执行。
//!
//! 持久化：保存到 savedInstance（`<data>/saved_instances/cli-standard/macros`，#208），
//! 行格式 `name<TAB>base64(code)`；旧版 `<workspace>/macros.txt` 首次加载时自动迁入。
//! `reload_macros` 重新从 savedInstance 加载。

use ::safer_ffi::option::TaggedOption;
use ::safer_ffi::prelude::*;
use base64::Engine as _;
use cli_core_types::{MacroDef, Result};
use hook_macro::register_hook;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

fn state_dir() -> PathBuf {
    tc_common::workspace_state_dir()
}

const SAVED_PLUGIN: &str = "cli-standard";
const SAVED_MACROS_KEY: &str = "macros";

fn legacy_macro_file() -> PathBuf {
    state_dir().join("macros.txt")
}

fn parse_into(map: &mut HashMap<String, String>, content: &str) {
    for line in content.lines() {
        let Some((name, encoded)) = line.split_once('\t') else {
            continue;
        };
        let name_trimmed = name.trim();
        if name_trimmed.is_empty() {
            continue;
        }
        if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(encoded.trim()) {
            if let Ok(code) = String::from_utf8(bytes) {
                map.insert(name_trimmed.to_string(), code);
            }
        }
    }
}

fn load_into(map: &mut HashMap<String, String>) {
    if let Some(content) = crate::saved_instances::get_raw(SAVED_PLUGIN, SAVED_MACROS_KEY) {
        parse_into(map, &content);
        return;
    }
    // 旧版 workspace 宏文件迁移：读入后写入 savedInstance。
    let Ok(content) = std::fs::read_to_string(legacy_macro_file()) else {
        return;
    };
    parse_into(map, &content);
    if !map.is_empty() {
        save(map);
    }
}

fn save(map: &HashMap<String, String>) {
    let mut content = String::new();
    for (k, v) in map {
        content
            .push_str(&format!("{k}\t{}\n", base64::engine::general_purpose::STANDARD.encode(v)));
    }
    crate::saved_instances::put_raw(SAVED_PLUGIN, SAVED_MACROS_KEY, &content);
}

static MAP: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(|| {
    let mut m = HashMap::new();
    load_into(&mut m);
    Mutex::new(m)
});

#[register_hook]
fn set_macro(r#macro: &MacroDef, out: Out<'_, MacroDef>) -> Result {
    let mut map = MAP.lock().unwrap();
    map.insert(r#macro.name.to_string(), r#macro.code.to_string());
    save(&map);
    out.write(r#macro.clone());
    Result::success()
}

#[register_hook]
fn exists_macro(name: &safer_ffi::String) -> Result {
    let map = MAP.lock().unwrap();
    if map.contains_key(&**name) { Result::success() } else { Result::error("not found") }
}

#[register_hook]
fn get_macro(name: &safer_ffi::String, out: Out<'_, TaggedOption<safer_ffi::String>>) -> Result {
    let map = MAP.lock().unwrap();
    let value = map.get(&**name).cloned().map(|v| v.into()).into();
    out.write(value);
    Result::success()
}

#[register_hook]
fn remove_macro(name: &safer_ffi::String, out: Out<'_, TaggedOption<safer_ffi::String>>) -> Result {
    let mut map = MAP.lock().unwrap();
    let old = map.remove(&**name).map(|v| v.into()).into();
    save(&map);
    out.write(old);
    Result::success()
}

#[register_hook]
fn get_all_macros(out: Out<'_, safer_ffi::vec::Vec<MacroDef>>) -> Result {
    let map = MAP.lock().unwrap();
    let vec: safer_ffi::vec::Vec<MacroDef> =
        map.iter().map(|(k, v)| MacroDef::new(k, v)).collect::<Vec<_>>().into();
    out.write(vec);
    Result::success()
}

#[register_hook]
fn clear_all_macros() -> Result {
    let mut map = MAP.lock().unwrap();
    map.clear();
    save(&map);
    Result::success()
}

/// 重新从当前 workspace 的宏文件加载（切换 workspace 后调用）。
#[register_hook]
fn reload_macros() -> Result {
    let mut map = MAP.lock().unwrap();
    map.clear();
    load_into(&mut map);
    Result::success()
}
