//! 客户端会话（session）骨架。
//!
//! 会话代表一个已连接的客户端。当前只提供注册表骨架，
//! 真实连接的建立 / 断开由后续传输层驱动（见 `sessions.rs` 类型）。

use hook_macro::register_hook;
use safer_ffi::ffi_export;
use safer_ffi::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};

use srv_core_types::Result;
use srv_core_types::plugin_fn_types::SessionEventFn;
use srv_core_types::sessions::SessionInfo;
use std::collections::HashMap;
use std::os::raw::c_char;
use std::sync::{LazyLock, Mutex};

/// Session event codes passed to [`SessionEventFn`] listeners.
// 宿主与插件共享的 ABI 事件编号；本 crate 仅在测试和文档中引用。
#[allow(dead_code)]
pub const SESSION_EVENT_OPENED: i32 = 0;
#[allow(dead_code)]
pub const SESSION_EVENT_CLOSED: i32 = 1;

/// 会话生命周期监听器表（插件经 [`register_session_callback`] 注册）。
static SESSION_CALLBACKS: LazyLock<Mutex<Vec<SessionEventFn>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

/// 会话表：会话 id → 会话信息。
static SESSION_MAP: LazyLock<Mutex<HashMap<String, SessionInfo>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 添加一个会话（id 已存在则失败）。
#[register_hook]
pub fn add_session(session: &SessionInfo) -> Result {
    let mut map = SESSION_MAP.lock().unwrap();
    let key = session.id.to_string();
    if map.contains_key(&key) {
        Result::error("already exists")
    } else {
        map.insert(key, session.clone());
        Result::success()
    }
}

/// 移除一个会话。
#[register_hook]
pub fn remove_session(id: &safer_ffi::String) -> Result {
    let mut map = SESSION_MAP.lock().unwrap();
    if map.remove(&id.to_string()).is_some() {
        Result::success()
    } else {
        Result::error("not found")
    }
}

/// 会话是否存在。
#[register_hook]
pub fn has_session(id: &safer_ffi::String) -> Result {
    let map = SESSION_MAP.lock().unwrap();
    if map.contains_key(&id.to_string()) { Result::success() } else { Result::error("not found") }
}

/// 当前会话数量（经出参回填；状态经 Result.code 表达）。
#[register_hook]
pub fn session_count(out: Out<'_, i32>) -> Result {
    let map = SESSION_MAP.lock().unwrap();
    out.write(map.len() as i32);
    Result::success()
}

/// 清空所有会话。
#[register_hook]
pub fn clear_sessions() -> Result {
    let mut map = SESSION_MAP.lock().unwrap();
    map.clear();
    Result::success()
}

/// 获取全部会话信息。
#[register_hook]
pub fn get_all_sessions(out: Out<'_, safer_ffi::Vec<SessionInfo>>) -> Result {
    let map = SESSION_MAP.lock().unwrap();
    let sessions: Vec<SessionInfo> = map.values().cloned().collect();
    out.write(sessions.into());
    Result::success()
}

/// 注册会话生命周期回调（打开 / 关闭时由宿主经 [`tc_srv_session_event`] 触发）。
#[ffi_export]
pub fn register_session_callback(callback: SessionEventFn) -> Result {
    SESSION_CALLBACKS.lock().unwrap().push(callback);
    Result::success()
}

/// 清空全部会话生命周期回调（测试用）。
#[register_hook]
pub fn clear_session_callbacks() -> Result {
    SESSION_CALLBACKS.lock().unwrap().clear();
    Result::success()
}

/// 触发一次会话生命周期事件（宿主在会话建立 / 断开时调用）。
/// `user` 为 `user@ip` 的 C 字符串，`event` 见 [`SESSION_EVENT_OPENED`] /
/// [`SESSION_EVENT_CLOSED`]。返回被调用的回调数量。
#[unsafe(no_mangle)]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn tc_srv_session_event(user: *const c_char, event: i32) -> i32 {
    let callbacks = SESSION_CALLBACKS.lock().unwrap().clone();
    for callback in &callbacks {
        callback(user, event);
    }
    callbacks.len() as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI32, Ordering};

    static LAST_EVENT: AtomicI32 = AtomicI32::new(-1);

    extern "C" fn record(_user: *const c_char, event: i32) {
        LAST_EVENT.store(event, Ordering::SeqCst);
    }

    #[test]
    fn session_event_reaches_registered_callbacks() {
        unsafe {
            assert_eq!(clear_session_callbacks().code, 0);
            assert_eq!(register_session_callback(record).code, 0);
        }
        let user = b"alice@127.0.0.1\0";
        let n = tc_srv_session_event(user.as_ptr() as *const c_char, SESSION_EVENT_CLOSED);
        assert_eq!(n, 1);
        assert_eq!(LAST_EVENT.load(Ordering::SeqCst), SESSION_EVENT_CLOSED);
        let n = tc_srv_session_event(user.as_ptr() as *const c_char, SESSION_EVENT_OPENED);
        assert_eq!(n, 1);
        assert_eq!(LAST_EVENT.load(Ordering::SeqCst), SESSION_EVENT_OPENED);
        unsafe {
            assert_eq!(clear_session_callbacks().code, 0);
        }
        assert_eq!(tc_srv_session_event(user.as_ptr() as *const c_char, SESSION_EVENT_OPENED), 0);
    }
}
