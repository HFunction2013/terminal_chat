//! Host-side FFI symbol types shared by the TUI and REPL front-ends (#169).
//!
//! These aliases carry no UI dependencies, so they stay available when the
//! `enable-tui` feature is off and only the REPL front-end is compiled, so the
//! UI-only aliases are allowed to go unused in a REPL-only build.

#![allow(dead_code)]

use cli_core_types::Result;
use safer_ffi::option::TaggedOption;
use safer_ffi::prelude::*;
use std::mem::ManuallyDrop;

/// 拉取积压推送的 FFI 符号类型。
pub type PushDrainFn = unsafe extern "C" fn() -> safer_ffi::vec::Vec<safer_ffi::String>;

/// 读取会话/全局选项的 FFI 符号类型（cli-core `get_session_option` /
/// `get_global_option`，两者签名一致）。
pub type GetOptionFn = unsafe extern "C" fn(
    &safer_ffi::String,
    Out<'_, TaggedOption<safer_ffi::String>>,
) -> cli_core_types::Result;

/// 列举已注册选项 key 的 FFI 符号类型（cli-core `get_registered_options`）。
pub type GetRegisteredOptionsFn =
    unsafe extern "C" fn(Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> cli_core_types::Result;

/// 查询某选项 key 静态取值候选的 FFI 符号类型（cli-core `get_option_values`）。
pub type GetOptionValuesFn = unsafe extern "C" fn(
    &safer_ffi::String,
    Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
) -> cli_core_types::Result;

/// 列举顶层命令名的 FFI 符号类型（cli-core `list_commands`）。
pub type ListCommandsFn =
    unsafe extern "C" fn(Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> cli_core_types::Result;

/// 列举指定父命令直接子命令名的 FFI 符号类型（cli-core `list_subcommands`）。
pub type ListSubcommandsFn = unsafe extern "C" fn(
    &safer_ffi::String,
    Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
) -> cli_core_types::Result;

/// 查询命令路径参数规格的 FFI 符号类型（cli-core `arg_spec`）；出参一行 `kind|custom`。
pub type ArgSpecFn = unsafe extern "C" fn(
    &safer_ffi::String,
    &i32,
    Out<'_, safer_ffi::String>,
) -> cli_core_types::Result;

/// 参数补全转发回调（cli-core `complete_arg`）：按首词归属路由到插件 `tc_complete_arg`。
pub type CompleteArgHostFn = unsafe extern "C" fn(
    &safer_ffi::Vec<safer_ffi::String>,
    &i32,
    &safer_ffi::String,
    Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
) -> cli_core_types::Result;

/// 切换 TUI/REPL 输出模式的 FFI 符号类型。
pub type SetTuiModeFn = unsafe extern "C" fn(bool);

/// 通知 core 当前是否处于 GUI 前端（TUI/GUI 共用的输出缓冲之外再区分窗口模式）。
pub type SetGuiModeFn = unsafe extern "C" fn(bool);

/// 取走 TUI 命令输出缓冲的 FFI 符号类型。
pub type OutputDrainFn = unsafe extern "C" fn() -> safer_ffi::vec::Vec<safer_ffi::String>;

/// 查询终端是否正被外部子进程占用（1 占用 / 0 空闲）的 FFI 符号类型。
pub type TerminalBusyFn = unsafe extern "C" fn() -> i32;

/// 列出已注册菜单项的 FFI 符号类型（cli-core `get_menu_items`）。
pub type GetMenuItemsFn =
    unsafe extern "C" fn(Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result;

/// 按命令名取表单规格的 FFI 符号类型（cli-core `get_form_spec`）。
pub type GetFormSpecFn = unsafe extern "C" fn(
    &safer_ffi::String,
    Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
) -> Result;

/// 列出已注册侧栏大项的 FFI 符号类型（cli-core `get_side_sections`）。
pub type GetSideSectionsFn =
    unsafe extern "C" fn(Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result;

/// 列出已注册侧栏小项的 FFI 符号类型（cli-core `get_side_items`）。
pub type GetSideItemsFn =
    unsafe extern "C" fn(Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result;

/// 列出已注册底部片段的 FFI 符号类型（cli-core `get_bottom_fragments`）。
pub type GetBottomFragmentsFn =
    unsafe extern "C" fn(Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result;

/// 列出全部 View 的 FFI 符号类型（cli-core `list_views`，#207）。
pub type ListViewsFn =
    unsafe extern "C" fn(Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result;

/// 列出当前 View 输出区组件的 FFI 符号类型（cli-core `get_view_components`，#207）。
pub type GetViewComponentsFn =
    unsafe extern "C" fn(Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result;

/// 读取静态通知栈的 FFI 符号类型（cli-core `get_notifications`）。
pub type GetNotificationsFn =
    unsafe extern "C" fn(Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result;

/// 读取动态通知列表的 FFI 符号类型（cli-core `get_dynamic_notifications`）。
pub type GetDynamicNotificationsFn =
    unsafe extern "C" fn(Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>) -> Result;

/// 移除一条静态通知（cli-core `remove_notification`）。
pub type RemoveNotificationFn = unsafe extern "C" fn(&safer_ffi::String) -> Result;

/// 展开/折叠一条静态通知（cli-core `toggle_notification_expand`）。
pub type ToggleNotificationExpandFn = unsafe extern "C" fn(&safer_ffi::String) -> Result;

pub(crate) fn opt_get(get: &GetOptionFn, key: &str) -> String {
    let mut buf: ManuallyDrop<TaggedOption<safer_ffi::String>> =
        ManuallyDrop::new(TaggedOption::None);
    let _res = unsafe { get(&key.into(), Out::from(&mut buf)) };
    match ManuallyDrop::into_inner(buf) {
        TaggedOption::Some(v) => v.to_string(),
        TaggedOption::None => String::new(),
    }
}

/// 读取有效选项值：会话（session）设置优先，未设置（或为空串）时回退全局。
pub(crate) fn opt_get_effective(
    get_session: Option<&GetOptionFn>,
    get_global: &GetOptionFn,
    key: &str,
) -> String {
    if let Some(session) = get_session {
        let mut buf: ManuallyDrop<TaggedOption<safer_ffi::String>> =
            ManuallyDrop::new(TaggedOption::None);
        let _res = unsafe { session(&key.into(), Out::from(&mut buf)) };
        if let TaggedOption::Some(v) = ManuallyDrop::into_inner(buf) {
            // 会话存了空串视为未设置，避免空值把全局真值盖掉。
            if !v.is_empty() {
                return v.to_string();
            }
        }
    }
    opt_get(get_global, key)
}

/// 全局选项真值判定：`on/true/1/yes/y/enabled`（大小写、首尾空白不敏感）。
///
/// 只有 TUI 前端会问"这个选项开着吗"；REPL-only 构建里保留实现是为了让
/// 共享的 `host_api` 在两个变体间保持同一份代码，因此允许它未被调用。
#[allow(dead_code)]
pub(crate) fn is_truthy(v: &str) -> bool {
    matches!(
        v.trim().to_lowercase().as_str(),
        "on" | "true" | "1" | "yes" | "y" | "enabled" | "enable"
    )
}

pub(crate) fn random_nickname() -> String {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    let suffix: String = (0..2).map(|_| (b'a' + rng.gen_range(0..26)) as char).collect();
    format!("hf{suffix}")
}

/// 计算自动连接种子要执行的命令：缺省才补本地回环与随机昵称，最后连接。
pub(crate) fn seed_argv(server: &str, username: &str) -> Vec<Vec<String>> {
    let mut cmds: Vec<Vec<String>> = Vec::new();
    if server.is_empty() {
        cmds.push(vec![
            "setg".to_string().into(),
            "SERVER".to_string().into(),
            "127.0.0.1".to_string().into(),
        ]);
        cmds.push(vec![
            "setg".to_string().into(),
            "PORT".to_string().into(),
            "50051".to_string().into(),
        ]);
    }
    if username.is_empty() {
        let nick = random_nickname();
        cmds.push(vec!["setg".to_string().into(), "USERNAME".to_string().into(), nick]);
    }
    cmds.push(vec!["connect".to_string().into()]);
    cmds
}
