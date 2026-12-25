//! 插件 savedInstance：插件级持久化数据目录（#208）。
//!
//! 路径：`<base>/saved_instances/<plugin>/<key>`。`base` 默认 [`tc_common::data_dir`]
//! （`$TC_DATA_DIR` 或 `~/.terminal_chat`），宿主/插件可用 [`set_saved_instance_base`]
//! 覆盖（如 portable 模式指向 `./terminal_chat`）。
//!
//! 生命周期：#208 约定——卸载（`unload`）保留 savedInstance；terminate / 卸载删除
//! 插件（`plugin terminate`、`tcpm uninstall`）时清空该插件目录。

use ::safer_ffi::prelude::*;
use cli_core_types::Result;
use hook_macro::register_hook;
use safer_ffi::option::TaggedOption;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

static BASE_OVERRIDE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// 当前 savedInstance 根（数据根目录）。
pub fn base_dir() -> PathBuf {
    BASE_OVERRIDE.lock().unwrap().clone().unwrap_or_else(tc_common::data_dir)
}

/// 标准客户端插件（`cli-standard`）的 savedInstance 归属名。
pub(crate) const CLIENT_PLUGIN: &str = "cli-standard";
const RECEIVED_KEY: &str = "received_messages";
const RECEIVED_MAX_LINES: usize = 500;

/// 写入一个 key 的纯文本（忽略错误：savedInstance 是尽力而为的持久化）。
pub(crate) fn put_raw(plugin: &str, key: &str, value: &str) {
    let _ = tc_common::saved_instance_put(&base_dir(), plugin, key, value.as_bytes());
}

/// 读取一个 key 的纯文本；不存在或读取失败返回 `None`。
pub(crate) fn get_raw(plugin: &str, key: &str) -> Option<String> {
    tc_common::saved_instance_get(&base_dir(), plugin, key)
        .ok()
        .flatten()
        .map(|b| String::from_utf8_lossy(&b).to_string())
}

/// 已收到的消息/通知行（内存缓存 + savedInstance 落盘，最多保留最近 500 行）。
static RECEIVED: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(load_received_lines()));

fn load_received_lines() -> Vec<String> {
    get_raw(CLIENT_PLUGIN, RECEIVED_KEY)
        .map(|s| s.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

/// 记录一条收到的消息/通知并落盘到 savedInstance（`cli-standard/received_messages`）。
pub(crate) fn record_received(line: &str) {
    if line.is_empty() {
        return;
    }
    let mut lines = RECEIVED.lock().unwrap();
    lines.push(line.to_string());
    if lines.len() > RECEIVED_MAX_LINES {
        let overflow = lines.len() - RECEIVED_MAX_LINES;
        lines.drain(0..overflow);
    }
    put_raw(CLIENT_PLUGIN, RECEIVED_KEY, &lines.join("\n"));
}

/// 已收到消息的历史快照（供测试与后续通知视图使用）。
#[allow(dead_code)]
pub fn received_history() -> Vec<String> {
    RECEIVED.lock().unwrap().clone()
}

/// 覆盖 savedInstance 的基准目录；空串清除覆盖、回到默认。
#[register_hook]
fn set_saved_instance_base(path: &safer_ffi::String) -> Result {
    let mut slot = BASE_OVERRIDE.lock().unwrap();
    let s = path.to_string();
    *slot = if s.trim().is_empty() { None } else { Some(PathBuf::from(s)) };
    Result::success()
}

/// 写入（覆盖）一个 key。
#[register_hook]
fn saved_instance_put(
    plugin: &safer_ffi::String,
    key: &safer_ffi::String,
    value: &safer_ffi::String,
) -> Result {
    match tc_common::saved_instance_put(&base_dir(), &plugin, &key, value.as_bytes()) {
        Ok(()) => Result::success(),
        Err(e) => Result::error(&e),
    }
}

/// 读取一个 key；不存在回传 `None`，出错 `code != 0`。
#[register_hook]
fn saved_instance_get(
    plugin: &safer_ffi::String,
    key: &safer_ffi::String,
    out: Out<'_, TaggedOption<safer_ffi::String>>,
) -> Result {
    match tc_common::saved_instance_get(&base_dir(), &plugin, &key) {
        Ok(found) => {
            let text = found.map(|b| String::from_utf8_lossy(&b).to_string());
            out.write(text.map(Into::into).into());
            Result::success()
        }
        Err(e) => {
            out.write(None.into());
            Result::error(&e)
        }
    }
}

/// 删除一个 key；不存在也返回成功。
#[register_hook]
fn saved_instance_delete(plugin: &safer_ffi::String, key: &safer_ffi::String) -> Result {
    match tc_common::saved_instance_delete(&base_dir(), &plugin, &key) {
        Ok(_) => Result::success(),
        Err(e) => Result::error(&e),
    }
}

/// 清空某插件的全部 savedInstance（terminate / uninstall 时调用）。
#[register_hook]
fn saved_instance_clear(plugin: &safer_ffi::String) -> Result {
    match tc_common::saved_instance_clear(&base_dir(), &plugin) {
        Ok(_) => Result::success(),
        Err(e) => Result::error(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::ManuallyDrop;

    /// Serializes tests that swap the process-wide `BASE_OVERRIDE`.
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn temp_base(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tc_cli_core_saved_{tag}_{}_{:?}",
            tc_common::now_secs(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn read_get(plugin: &str, key: &str) -> Option<String> {
        let mut buf: ManuallyDrop<TaggedOption<safer_ffi::String>> =
            ManuallyDrop::new(TaggedOption::None);
        let ret = unsafe { saved_instance_get(&plugin.into(), &key.into(), Out::from(&mut buf)) };
        assert_eq!(ret.code, 0, "{}", ret.message.to_string());
        let opt = ManuallyDrop::into_inner(buf);
        match opt {
            TaggedOption::Some(s) => Some(s.to_string()),
            TaggedOption::None => None,
        }
    }

    #[test]
    fn hooks_round_trip_under_the_base_and_clear_only_that_plugin() {
        let _guard = TEST_LOCK.lock().unwrap();
        let base = temp_base("hooks");
        unsafe {
            assert_eq!(
                set_saved_instance_base(&base.to_string_lossy().as_ref().to_string().into()).code,
                0
            );
        }
        assert_eq!(read_get("cli-standard", "macros"), None);
        assert_eq!(
            unsafe {
                saved_instance_put(&"cli-standard".into(), &"macros".into(), &"m1\tbQ==".into())
            }
            .code,
            0
        );
        assert_eq!(read_get("cli-standard", "macros").as_deref(), Some("m1\tbQ=="));
        assert!(base.join("saved_instances/cli-standard/macros").exists());
        // other plugin untouched by clear
        unsafe {
            assert_eq!(
                saved_instance_put(&"srv-standard".into(), &"state".into(), &"{}".into()).code,
                0
            );
            assert_eq!(saved_instance_clear(&"cli-standard".into()).code, 0);
        }
        assert_eq!(read_get("cli-standard", "macros"), None);
        assert_eq!(read_get("srv-standard", "state").as_deref(), Some("{}"));
        // unsafe names are refused with a non-zero code instead of touching the fs
        assert_ne!(
            unsafe { saved_instance_put(&"../evil".into(), &"k".into(), &"v".into()) }.code,
            0
        );
        // empty base resets the override
        unsafe {
            assert_eq!(set_saved_instance_base(&"".into()).code, 0);
        }
        assert_eq!(base_dir(), tc_common::data_dir());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn received_messages_are_recorded_under_cli_standard_and_capped() {
        let _guard = TEST_LOCK.lock().unwrap();
        let base = temp_base("received");
        unsafe {
            assert_eq!(
                set_saved_instance_base(&base.to_string_lossy().as_ref().to_string().into()).code,
                0
            );
        }
        RECEIVED.lock().unwrap().clear();
        record_received("!! [msg] first");
        record_received("!! [msg] second");
        let path = base.join("saved_instances/cli-standard/received_messages");
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("!! [msg] first"), "{saved}");
        assert!(saved.ends_with("!! [msg] second"), "{saved}");
        assert_eq!(
            received_history(),
            vec!["!! [msg] first".to_string(), "!! [msg] second".to_string()]
        );

        // Push past the cap: only the last RECEIVED_MAX_LINES remain.
        for i in 0..RECEIVED_MAX_LINES {
            record_received(&format!("line-{i}"));
        }
        let saved = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = saved.lines().collect();
        assert_eq!(lines.len(), RECEIVED_MAX_LINES);
        assert_eq!(lines[0], "line-0");
        assert_eq!(lines[RECEIVED_MAX_LINES - 1], format!("line-{}", RECEIVED_MAX_LINES - 1));

        RECEIVED.lock().unwrap().clear();
        unsafe {
            assert_eq!(set_saved_instance_base(&"".into()).code, 0);
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
