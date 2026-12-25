//! 底部状态栏整行回调登记（#90，批次 4b）。
//!
//! 插件登记一个逐帧底部回调：会话优先读取用户名 / 服务器 / 端口 / 静音态（空串
//! 回退全局），经 `get_current_freq` 读取当前频点，拼成与原内置状态栏一致的整行
//! 文本返回宿主。宿主只渲染回调文本。
//!
//! 三个读取符号在插件初始化时解析一次并缓存为静态函数指针；逐帧回调直接调用，
//! 不再每帧走动态库符号查找。

use cli_core_types::{GetCurrentFreqFn, GetGlobalOptionFn, GetSessionOptionFn};
use libloading::Library;
use safer_ffi::option::TaggedOption;
use safer_ffi::prelude::*;
use std::mem::ManuallyDrop;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// 初始化时一次性解析、逐帧复用的 core 读取符号。
struct CoreFns {
    get_global_option: GetGlobalOptionFn,
    get_session_option: GetSessionOptionFn,
    get_current_freq: GetCurrentFreqFn,
}

static CORE: OnceLock<CoreFns> = OnceLock::new();

/// 从动态库解析三个读取符号并写入缓存；重复调用安全（OnceLock 取首次）。
fn cache_core_fns(lib: &Library) {
    let _ = CORE.get_or_init(|| unsafe {
        CoreFns {
            get_global_option: *lib
                .get::<GetGlobalOptionFn>(b"get_global_option\0")
                .expect("Failed to get `get_global_option`"),
            get_session_option: *lib
                .get::<GetSessionOptionFn>(b"get_session_option\0")
                .expect("Failed to get `get_session_option`"),
            get_current_freq: *lib
                .get::<GetCurrentFreqFn>(b"get_current_freq\0")
                .expect("Failed to get `get_current_freq`"),
        }
    });
}

/// 经 coreapi 读取一个全局选项；未设置或调用失败返回 `None`。
fn read_global(key: &str) -> Option<String> {
    let core = CORE.get().expect("core symbols not initialized");
    let mut buf: ManuallyDrop<TaggedOption<safer_ffi::String>> =
        ManuallyDrop::new(TaggedOption::None);
    let _res = (core.get_global_option)(&key.into(), Out::from(&mut buf));
    match ManuallyDrop::into_inner(buf) {
        TaggedOption::Some(v) => Some(v.to_string()),
        TaggedOption::None => None,
    }
}

/// 经 coreapi 读取一个会话选项；未设置或调用失败返回 `None`。
fn read_session(key: &str) -> Option<String> {
    let core = CORE.get().expect("core symbols not initialized");
    let mut buf: ManuallyDrop<TaggedOption<safer_ffi::String>> =
        ManuallyDrop::new(TaggedOption::None);
    let _res = (core.get_session_option)(&key.into(), Out::from(&mut buf));
    match ManuallyDrop::into_inner(buf) {
        TaggedOption::Some(v) => Some(v.to_string()),
        TaggedOption::None => None,
    }
}

/// 会话优先、空串不盖全局真值；对齐宿主 `opt_get_effective` 口径。
fn read_effective(key: &str) -> String {
    match read_session(key) {
        Some(v) if !v.is_empty() => v,
        _ => read_global(key).unwrap_or_default(),
    }
}

/// 读取当前频点；未加入频点时返回 `None`。
fn read_freq() -> Option<String> {
    let core = CORE.get().expect("core symbols not initialized");
    let mut buf: ManuallyDrop<TaggedOption<safer_ffi::String>> =
        ManuallyDrop::new(TaggedOption::None);
    let _res = (core.get_current_freq)(Out::from(&mut buf));
    match ManuallyDrop::into_inner(buf) {
        TaggedOption::Some(v) => Some(v.to_string()),
        TaggedOption::None => None,
    }
}

/// 状态栏静态词标签：回调经 [`crate::tr`] 取当前语言译文；纯函数测试直接注入
/// 英文标签，不依赖 core 运行时词典。
struct StatusLabels {
    guest: String,
    offline: String,
    freq: String,
}

/// 拼接待渲染的状态栏整行（纯函数，便于单测覆盖空值回退口径）。
/// 用户名 / 服务器 / 端口 / 频点 / 时间戳等数据原样拼接；静态词取自 `labels`。
fn compose_status_line(
    username: &str,
    server: &str,
    port: &str,
    freq: &str,
    ts: &str,
    labels: &StatusLabels,
) -> String {
    let who = if username.is_empty() { &labels.guest } else { username };
    let host = if server.is_empty() {
        labels.offline.clone()
    } else if port.is_empty() {
        server.to_string()
    } else {
        format!("{server}:{port}")
    };
    format!("{who}@{host} | {} {freq} | {ts}", labels.freq)
}

/// 时间戳在 `TIMESTAMP=human`（默认）时渲染为本地日期时间，`raw` 时保留 epoch 秒。
/// 点击状态栏切到另一种形态（`clock` 命令），偏好记在全局选项里跨会话保留。
fn render_timestamp(secs: u64, mode: &str) -> String {
    if mode.trim().eq_ignore_ascii_case("raw") {
        return secs.to_string();
    }
    match chrono::DateTime::from_timestamp(secs as i64, 0) {
        Some(utc) => utc.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string(),
        None => secs.to_string(),
    }
}

/// 逐帧底部回调：取当前状态拼成整行文本；空串表示本帧无片段。
pub unsafe extern "C" fn status_bar_callback() -> safer_ffi::String {
    let username = read_effective("USERNAME");
    let server = read_effective("SERVER");
    let port = read_effective("PORT");
    let freq = read_freq().unwrap_or_else(|| "-".to_string());
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let ts = render_timestamp(secs, &read_effective("TIMESTAMP"));
    let labels = StatusLabels {
        guest: crate::tr("std.status.guest"),
        offline: crate::tr("std.status.offline"),
        freq: crate::tr("std.status.freq"),
    };
    compose_status_line(&username, &server, &port, &freq, &ts, &labels).into()
}

/// 向 cli-core 注册表登记底部整行回调。
pub fn register_statusbar(lib: &Library) {
    cache_core_fns(lib);
    cli_core_macros::load_core_symbols!(lib, register_bottom_callback);
    let cb: cli_core_types::ui::BottomFragmentFn = status_bar_callback;
    let _ = register_bottom_callback(&cb);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn english_labels() -> StatusLabels {
        StatusLabels { guest: "guest".into(), offline: "offline".into(), freq: "freq".into() }
    }

    #[test]
    fn compose_line_falls_back_to_defaults() {
        let line = compose_status_line("", "", "", "-", "0", &english_labels());
        assert_eq!(line, "guest@offline | freq - | 0");
    }

    #[test]
    fn compose_line_renders_host_and_freq() {
        let line =
            compose_status_line("alice", "127.0.0.1", "50051", "lobby", "1700", &english_labels());
        assert_eq!(line, "alice@127.0.0.1:50051 | freq lobby | 1700");
    }

    #[test]
    fn compose_line_omits_port_when_empty() {
        let line = compose_status_line("bob", "example.com", "", "-", "1", &english_labels());
        assert_eq!(line, "bob@example.com | freq - | 1");
    }

    /// E.10: the unused `sound`/`quiet` words are gone from the status bar (#210).
    #[test]
    fn compose_line_has_no_sound_or_quiet_segment() {
        let line = compose_status_line("bob", "example.com", "", "lobby", "1", &english_labels());
        assert!(!line.contains("sound"), "{line}");
        assert!(!line.to_lowercase().contains("quiet"), "{line}");
    }

    /// E.11: `TIMESTAMP=human` is the default, `raw` keeps the epoch seconds.
    #[test]
    fn timestamp_renders_human_or_raw() {
        let human = render_timestamp(1_700_000_000, "");
        assert_eq!(human.len(), 19, "YYYY-MM-DD HH:MM:SS: {human}");
        assert!(human.starts_with("2023-") || human.starts_with("2024-"), "{human}");
        assert_eq!(render_timestamp(1_700_000_000, "raw"), "1700000000");
        assert_eq!(render_timestamp(1_700_000_000, "RAW"), "1700000000");
    }
}
