//! 客户端会话状态：一个 freq 是一个会话。
//!
//! `join_freq`/`create_freq` 成功后记录为当前会话；`background` 只挂起当前
//! freq（本地放入后台列表，不发 leave_freq——切换会话不算离开频点，服务端
//! 保留成员关系与未读，#208）；`foreground` 恢复最近挂起的 freq（重新
//! join_freq，已在频点时服务端只校正上下文）；`sessions` 列出当前与后台会话。

use std::sync::{LazyLock, Mutex};

static CURRENT_FREQ: LazyLock<Mutex<Option<String>>> = LazyLock::new(|| Mutex::new(None));
static BACKGROUND_FREQS: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// 记录当前会话（join/create 成功后调用），并从后台列表移除同名项。
/// 切换前若已有其它当前会话，自动挂入后台列表（避免会话在切换中丢失）。
pub fn set_current(freq: &str) {
    let mut cur = CURRENT_FREQ.lock().unwrap();
    if let Some(prev) = cur.clone() {
        if prev != freq {
            BACKGROUND_FREQS.lock().unwrap().push(prev);
        }
    }
    BACKGROUND_FREQS.lock().unwrap().retain(|f| f != freq);
    *cur = Some(freq.to_string());
}

/// 清空当前会话（leave_freq 成功后调用）。
pub fn clear_current() {
    *CURRENT_FREQ.lock().unwrap() = None;
}

/// 当前会话。
pub fn current() -> Option<String> {
    CURRENT_FREQ.lock().unwrap().clone()
}

/// 挂起当前会话：取走 CURRENT_FREQ 并放入后台列表（background 用）。
pub fn background_current() -> Option<String> {
    let f = CURRENT_FREQ.lock().unwrap().take();
    if let Some(f) = &f {
        BACKGROUND_FREQS.lock().unwrap().push(f.clone());
    }
    f
}

/// 恢复最近挂起的会话（foreground 用）。
pub fn foreground_next() -> Option<String> {
    BACKGROUND_FREQS.lock().unwrap().pop()
}

/// 按名从后台取出会话（sessions interact 用）。返回是否取出成功。
pub fn take_background(freq: &str) -> bool {
    let mut bg = BACKGROUND_FREQS.lock().unwrap();
    if let Some(i) = bg.iter().position(|f| f == freq) {
        bg.remove(i);
        true
    } else {
        false
    }
}

/// (当前会话, 后台会话列表)。
pub fn all() -> (Option<String>, Vec<String>) {
    (current(), BACKGROUND_FREQS.lock().unwrap().clone())
}
