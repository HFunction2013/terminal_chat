//! 服务端插件 savedInstance：插件级持久化数据目录（#208）。
//!
//! 路径：`<base>/saved_instances/<plugin>/<key>`。`base` 默认
//! [`tc_common::server_data_dir`]（`$TC_SRV_DATA_DIR` 或 `~/.terminal_chat/server`），
//! 宿主可用 [`set_saved_instance_base`] 覆盖。
//! 生命周期与客户端一致：卸载保留，terminate / uninstall 清空该插件目录。

use ::safer_ffi::prelude::*;
use hook_macro::register_hook;
use safer_ffi::option::TaggedOption;
use srv_core_types::Result;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

static BASE_OVERRIDE: LazyLock<Mutex<Option<PathBuf>>> = LazyLock::new(|| Mutex::new(None));

/// 当前 savedInstance 根（服务端数据根目录）。
pub fn base_dir() -> PathBuf {
    BASE_OVERRIDE.lock().unwrap().clone().unwrap_or_else(tc_common::server_data_dir)
}

/// 覆盖 savedInstance 的基准目录；空串清除覆盖、回到默认。
#[register_hook]
pub fn set_saved_instance_base(path: &safer_ffi::String) -> Result {
    let mut slot = BASE_OVERRIDE.lock().unwrap();
    let s = path.to_string();
    *slot = if s.trim().is_empty() { None } else { Some(PathBuf::from(s)) };
    Result::success()
}

/// 写入（覆盖）一个 key。
#[register_hook]
pub fn saved_instance_put(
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
pub fn saved_instance_get(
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
pub fn saved_instance_delete(plugin: &safer_ffi::String, key: &safer_ffi::String) -> Result {
    match tc_common::saved_instance_delete(&base_dir(), &plugin, &key) {
        Ok(_) => Result::success(),
        Err(e) => Result::error(&e),
    }
}

/// 清空某插件的全部 savedInstance（terminate / uninstall 时调用）。
#[register_hook]
pub fn saved_instance_clear(plugin: &safer_ffi::String) -> Result {
    match tc_common::saved_instance_clear(&base_dir(), &plugin) {
        Ok(_) => Result::success(),
        Err(e) => Result::error(&e),
    }
}
