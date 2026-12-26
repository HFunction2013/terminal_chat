use anyhow::Result;
use base64::{Engine as _, engine::general_purpose};
use clap::Command;
use clap_complete::engine::complete;
use cli_core_types::{
    GetAllPluginsFn, GetCurrentLangFn, IsInCmdFn, IsNamespaceActiveFn, LoadPluginFn,
    MountNamespaceFn, PluginMetadata, RunCommandFn, SetInterruptedFn,
    plugin_fn_types::ListRemoteDirFn,
};
#[cfg(not(debug_assertions))]
use crossterm::terminal::{EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    execute,
};
use figlet_rs::FIGlet;
use indicatif::{ProgressBar, ProgressStyle};
#[cfg(unix)]
use libc::{SIGTSTP, signal};
use libloading::{Library, Symbol};
use lolcat::{Config, Printer, choose_color_mode, initial_offset};
use rand::Rng;
use rustyline::{
    Context, Editor, ExternalPrinter, Helper,
    completion::{Completer, Pair},
    error::ReadlineError,
    highlight::Highlighter,
    hint::Hinter,
    validate::Validator,
};
use safer_ffi::prelude::*;
use sha2::{Digest, Sha256};
use shell_words::split;
use std::{
    ffi::OsString,
    io::{self, IsTerminal, stdout},
    mem::ManuallyDrop,
    path::Path,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    sync::{Arc, Mutex, OnceLock},
    thread,
    time::Duration,
};
use which_dylib::{FindError, FindLibBuilder};

const FORTUNE_TEXT: &str = include_str!("../assets/fortune-people.txt");
static CLI_CORE: OnceLock<Library> = OnceLock::new();
fn get_cli_core() -> &'static Library {
    match FindLibBuilder::new().find_result("cli_core") {
        Ok(s) => {
            let lib_path = s.to_str().expect("Failed to convert `PathBuf` to `&str`");

            CLI_CORE.get_or_init(|| unsafe {
                Library::new(lib_path)
                    .unwrap_or_else(|e| panic!("Failed to load library '{}': {}", lib_path, e))
            })
        }
        Err(e) => match e {
            FindError::NotFound(s) => panic!("NotFoundError: {}", s),
            FindError::Ambiguous(v) => panic!("AmbiguousError: {:?}", v),
        },
    }
}

/// 硬重启信号读取：`1` 表示有待处理的硬重启请求。
type TakeRestartFn = extern "C" fn() -> i32;

/// 退出当前进程并以相同可执行文件、原始参数自拉起一个新客户端进程。
/// 在命令 worker 线程内、命令完成后调用；永不返回。
fn respawn_self() -> ! {
    #[cfg(not(debug_assertions))]
    let _ = execute!(stdout(), LeaveAlternateScreen, Show);
    let exe = std::env::current_exe().unwrap_or_else(|_| {
        std::env::current_dir().unwrap_or_else(|_| Path::new(".").to_path_buf()).join("tc-cli")
    });
    let args: Vec<String> = std::env::args().collect();
    let _ = std::process::Command::new(exe).args(args.iter().skip(1)).spawn();
    std::process::exit(0);
}

/// 非 panic 路径定位 cli-core 动态库；测试 / 旧核心环境缺失时返回 `None`，
/// 供语言探测等可选符号使用，不阻断启动与单测。
fn try_get_cli_core() -> Option<&'static Library> {
    static LIB: OnceLock<Option<Library>> = OnceLock::new();
    LIB.get_or_init(|| {
        FindLibBuilder::new().find("cli_core").and_then(|p| unsafe { Library::new(p).ok() })
    })
    .as_ref()
}

/// core `get_current_lang` 符号缓存；旧核心无此符号时为 `None`，回退英文。
static CURRENT_LANG_FN: OnceLock<Option<GetCurrentLangFn>> = OnceLock::new();

fn current_lang_fn() -> Option<GetCurrentLangFn> {
    *CURRENT_LANG_FN.get_or_init(|| {
        let lib = try_get_cli_core()?;
        unsafe { lib.get::<GetCurrentLangFn>(b"get_current_lang\0").ok().map(|s| *s) }
    })
}

/// 宿主翻译辅助：经 core `get_current_lang` 取当前语言序号
/// （`0`→En，`1`→ZhCn，`2`→ZhTw，`3`→Ja，其余→英文），
/// 再查编译期词典；符号缺失回退英文。REPL 与 TUI 两条路径共用，`setg LANGUAGE`
/// 后由 core 现场解析，下次调用即取到新语言。
pub(crate) fn tr(key: &str) -> &str {
    let lang = match current_lang_fn() {
        Some(f) => {
            let mut ord: i32 = 0;
            let _ = f(Out::from(&mut ord));
            match ord {
                1 => crate::i18n::Lang::ZhCn,
                2 => crate::i18n::Lang::ZhTw,
                3 => crate::i18n::Lang::Ja,
                _ => crate::i18n::Lang::En,
            }
        }
        None => crate::i18n::Lang::En,
    };
    crate::i18n::t_lang(lang, key)
}

/// cli-core 导出：取走异步推送队列（safer_ffi Vec<String>，C ABI）。
type PushDrainFn = unsafe extern "C" fn() -> safer_ffi::Vec<safer_ffi::String>;

/// cli-core 导出：注册终端挂起 / 恢复钩子（参数为函数地址，0 表示未注册）。
type SetHooksFn = extern "C" fn(i64, i64);

/// 崩溃回捞（#184）：panic 时把脱敏后的崩溃摘要写成待发送的反馈报告，
/// 下次启动由 [`report_pending_feedback`] 提示用户确认。
fn install_crash_feedback_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let dir = tc_common::workspace_state_dir();
        let _ = std::fs::create_dir_all(&dir);
        let body = tc_common::sanitize_log(&format!("crash: {info}"));
        let _ = std::fs::write(dir.join("feedback_pending.txt"), body);
        default_hook(info);
    }));
}

/// 启动时检查上次崩溃保留的报告，提示用户确认发送或丢弃。
fn report_pending_feedback() {
    let path = tc_common::workspace_state_dir().join("feedback_pending.txt");
    if path.is_file() {
        println!("{}", crate::tr("start.feedback_pending"));
    }
}

/// 注册终端挂起 / 恢复钩子到 cli-core；符号缺失（旧核心）时静默回退。
fn register_terminal_hooks(suspend: *const (), resume: *const ()) {
    let lib = get_cli_core();
    if let Ok(set_hooks) = unsafe { lib.get::<SetHooksFn>(b"tc_cli_set_terminal_hooks") } {
        set_hooks(suspend as i64, resume as i64);
    }
}

/// TUI 挂起：离开 alt 屏并恢复进入 TUI 前的原始终端态，交给外部子进程。
extern "C" fn tui_terminal_suspend() -> cli_core_types::Result {
    #[cfg(feature = "enable-tui")]
    edit_tui::sys::suspend_terminal();
    cli_core_types::Result::success()
}

/// TUI 恢复：重切 raw 模式并重进 alt 屏；下一帧由事件循环整屏重绘。
extern "C" fn tui_terminal_resume() -> cli_core_types::Result {
    #[cfg(feature = "enable-tui")]
    let _ = edit_tui::sys::resume_terminal();
    cli_core_types::Result::success()
}

/// REPL 挂起：离开 alt 屏并显示光标，把终端交给外部子进程。
extern "C" fn repl_terminal_suspend() -> cli_core_types::Result {
    #[cfg(not(debug_assertions))]
    {
        let _ = execute!(stdout(), LeaveAlternateScreen);
    }
    let _ = execute!(stdout(), Show);
    cli_core_types::Result::success()
}

/// REPL 恢复：重进 alt 屏并隐藏光标。
extern "C" fn repl_terminal_resume() -> cli_core_types::Result {
    #[cfg(not(debug_assertions))]
    {
        let _ = execute!(stdout(), EnterAlternateScreen);
    }
    let _ = execute!(stdout(), Hide);
    cli_core_types::Result::success()
}

/// cli-core 导出：阻塞等待推送队列非空（毫秒超时），返回 1 有待取项 / 0 超时。
type PushWaitFn = unsafe extern "C" fn(u32) -> i32;

fn install_ctrlc_handler() {
    let lib = get_cli_core();

    let is_in_cmd: Symbol<IsInCmdFn> =
        unsafe { lib.get(b"is_in_cmd") }.expect("Failed to find symbol 'is_in_cmd'");
    let set_interrupted: Symbol<SetInterruptedFn> =
        unsafe { lib.get(b"set_interrupted") }.expect("Failed to find symbol 'set_interrupted'");

    ctrlc::set_handler(move || {
        let _ = set_interrupted(true);
        if is_in_cmd().code != 0 {
            #[cfg(not(debug_assertions))]
            let _ = execute!(stdout(), LeaveAlternateScreen);
            let _ = execute!(stdout(), Show);
            std::process::exit(0);
        }
        eprintln!("{}", crate::tr("repl.interrupt_hint"));
    })
    .expect("failed to install Ctrl+C handler");
}

#[allow(dead_code)] // `t` / `detect_lang_env` 保留供测试与兜底，生产路径走 `tr()`。
mod i18n {
    include!(concat!(env!("OUT_DIR"), "/i18n_cli.rs"));
}
mod frontend_msg;
#[cfg(feature = "enable-gui")]
mod gui;
#[cfg(feature = "enable-tui")]
mod gui_view;
mod history;
mod host_api;
mod input_route;
#[cfg(feature = "enable-tui")]
mod notifications;
mod prompt_keys;
mod rc;
mod tasks;
#[cfg(feature = "enable-tui")]
mod tui;
#[cfg(not(feature = "enable-tui"))]
#[path = "tui_off.rs"]
mod tui;
mod typeahead;
#[cfg(feature = "enable-tui")]
mod ui_registry;
#[cfg(not(feature = "enable-tui"))]
#[path = "ui_registry_off.rs"]
mod ui_registry;
mod built_info {
    include!(concat!(env!("OUT_DIR"), "/built.rs"));
}

/// 选项命令在 key 位置的补全候选：仅当首词为选项命令且处于第 1 参（key）位置时，
/// 按大小写不敏感前缀过滤已注册选项。（仅测试沿用旧口径断言，生产路径走 core 表驱动。）
#[cfg(test)]
fn option_candidates(
    options: &[String],
    cmd: Option<&str>,
    arg_index: usize,
    prefix: &str,
) -> Vec<String> {
    let is_option_cmd = matches!(
        cmd,
        Some("set") | Some("setg") | Some("get") | Some("getg") | Some("unset") | Some("unsetg")
    );
    if !is_option_cmd || arg_index != 1 {
        return Vec::new();
    }
    let needle = prefix.to_uppercase();
    options.iter().filter(|o| o.to_uppercase().starts_with(&needle)).cloned().collect()
}

/// 构造 REPL 命令回显行，对齐 TUI 的 `tc> <cmd>` 口径。
fn repl_echo_line(input: &str) -> String {
    format!("tc> {input}")
}

/// rustyline Helper：桥接 `clap_complete`，并叠加 core 命令表 / 参数规格补全。
struct ClapHelper {
    cli: Command,
    /// 已注册选项 key 缓存（符号缺失时的回退；正常路径由 `get_registered_options` 实时拉取）。
    options: Vec<String>,
    /// 已加载插件快照缓存 `(name, namespace)`（符号缺失时的回退；正常路径由
    /// `get_all_plugins` 实时拉取，避免卸载后残留旧候选）。
    plugins: Vec<(String, String)>,
    /// core 命令表查询与自定义概念回调（可选符号，缺失时对应补全退化）。
    list_commands: Option<tui::ListCommandsFn>,
    list_subcommands: Option<tui::ListSubcommandsFn>,
    arg_spec: Option<tui::ArgSpecFn>,
    complete_arg: Option<tui::CompleteArgHostFn>,
    remote_list_dir: Option<ListRemoteDirFn>,
    /// 实时列举已加载插件（供插件名 / 命名空间参数位置补全，卸载后立即生效）。
    get_all_plugins: Option<GetAllPluginsFn>,
    /// 实时列举已注册选项 key（供选项参数位置补全，卸载后立即生效）。
    get_registered_options: Option<tui::GetRegisteredOptionsFn>,
    /// 选项静态取值候选回调（cli-core `get_option_values`）；缺失时值位置不补全。
    get_option_values: Option<tui::GetOptionValuesFn>,
}

impl Helper for ClapHelper {}

impl Completer for ClapHelper {
    type Candidate = Pair;

    fn complete(
        &self,
        line: &str,
        pos: usize,
        _ctx: &Context<'_>,
    ) -> rustyline::Result<(usize, Vec<Pair>)> {
        let before_cursor = &line[..pos];

        let args = match split(before_cursor) {
            Ok(a) => a,
            Err(_) => return Ok((pos, vec![])),
        };

        let trailing = before_cursor.ends_with(' ');
        let committed: Vec<String>;
        let prefix: String;
        if trailing {
            committed = args.clone();
            prefix = String::new();
        } else {
            committed = args[..args.len().saturating_sub(1)].to_vec();
            prefix = args.last().map(|s| s.to_string()).unwrap_or_default();
        }
        // 命令后参数序号（1 起），与 core `arg_spec` 口径一致。
        let arg_index = committed.len();

        let mut cli = self.cli.clone();

        // 首词命令名只取 core 实时表：clap 命令树在启动时构建，卸载插件后不重建，
        // 沿用其候选会残留已卸载插件的命令名。非首词位置仍保留 clap 的基础候选。
        let mut pairs: Vec<Pair> = if committed.is_empty() {
            Vec::new()
        } else {
            let args_os: Vec<OsString> = std::iter::once("tc-cli".to_string())
                .chain(args.clone())
                .map(OsString::from)
                .collect();
            let candidates =
                complete(&mut cli, args_os, arg_index, Some(Path::new("."))).unwrap_or_default();
            candidates
                .into_iter()
                .map(|c| {
                    let value = c.get_value().to_string_lossy().to_string();
                    Pair { display: value.clone(), replacement: value }
                })
                .collect()
        };

        // 叠加 core 命令表 / 子命令 / 参数规格 / 自定义概念候选，按前缀去重。
        for extra in self.core_candidates(&committed, arg_index, &prefix) {
            if !pairs.iter().any(|p| p.replacement == extra) {
                pairs.push(Pair { display: extra.clone(), replacement: extra });
            }
        }

        let start = if trailing {
            pos
        } else if args.is_empty() {
            0
        } else {
            let last_arg = args.last().unwrap();
            let last_arg_str = last_arg.to_string();
            before_cursor.rfind(&last_arg_str as &str).unwrap_or(pos - last_arg_str.len())
        };

        Ok((start, pairs))
    }
}

impl ClapHelper {
    /// 首词命令名 / 子命令 / 参数位置的 core 表驱动候选。
    fn core_candidates(&self, committed: &[String], arg_index: usize, prefix: &str) -> Vec<String> {
        if committed.is_empty() {
            return filter_prefix(self.fetch_command_names(), prefix);
        }
        let parent = committed[0].clone();
        if committed.len() == 1 {
            let subs = self.fetch_subcommands(&parent);
            if !subs.is_empty() {
                return filter_prefix(subs, prefix);
            }
        }
        self.arg_candidates(committed, arg_index, prefix)
    }

    /// 按参数规格类别取内置来源候选；自定义概念回退插件 `complete_arg` 回调。
    fn arg_candidates(&self, committed: &[String], arg_index: usize, prefix: &str) -> Vec<String> {
        use cli_core_types::ui::ui_field_kind as k;
        // `set`/`setg` 值位置：第二个已提交词是已注册选项 key，当前词为其值。
        if matches!(committed.first().map(|s| s.as_str()), Some("set") | Some("setg"))
            && committed.len() == 2
        {
            let key = committed[1].to_uppercase();
            if self.live_options().iter().any(|o| o.to_uppercase() == key) {
                return self.option_value_candidates(&committed[1], prefix);
            }
        }
        let path = committed.join(" ");
        let (kind, custom) = self.fetch_arg_spec(&path, arg_index as i32);
        if !custom.is_empty() {
            return self.custom_candidates(committed, arg_index, prefix);
        }
        match kind {
            k::OPTION_KEY => {
                let needle = prefix.to_uppercase();
                self.live_options()
                    .iter()
                    .filter(|o| o.to_uppercase().starts_with(&needle))
                    .cloned()
                    .collect()
            }
            k::PLUGIN => {
                filter_prefix(self.live_plugins().iter().map(|(n, _)| n.clone()).collect(), prefix)
            }
            k::NAMESPACE => filter_prefix(
                self.live_plugins().iter().map(|(_, ns)| ns.clone()).collect(),
                prefix,
            ),
            k::COMMAND => filter_prefix(self.fetch_command_names(), prefix),
            k::LOCAL_PATH => local_path_candidates(prefix),
            k::REMOTE_PATH => self.remote_candidates(prefix),
            // REPL 无成员快照；MEMBER 暂不补全，回退 clap 基础候选。
            _ => Vec::new(),
        }
    }

    /// 实时拉取已加载插件 `(name, namespace)`；符号缺失时回退启动快照。
    fn live_plugins(&self) -> Vec<(String, String)> {
        let Some(list) = self.get_all_plugins else {
            return self.plugins.clone();
        };
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<PluginMetadata>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        let _ = list(Out::from(&mut buf));
        ManuallyDrop::into_inner(buf)
            .iter()
            .map(|p| (p.name.to_string(), p.command_name.to_string()))
            .collect()
    }

    /// 实时拉取已注册选项 key；符号缺失时回退启动快照。
    fn live_options(&self) -> Vec<String> {
        let Some(list) = self.get_registered_options else {
            return self.options.clone();
        };
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        let _ = unsafe { list(Out::from(&mut buf)) };
        ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect()
    }

    /// 选项静态取值候选：经 core `get_option_values` 按该 key 的类别取候选并前缀过滤。
    fn option_value_candidates(&self, key: &str, prefix: &str) -> Vec<String> {
        let Some(get) = self.get_option_values else { return Vec::new() };
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        let _ = unsafe { get(&key.into(), Out::from(&mut buf)) };
        let values: Vec<String> =
            ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect();
        filter_prefix(values, prefix)
    }

    fn fetch_command_names(&self) -> Vec<String> {
        let Some(list) = self.list_commands else { return Vec::new() };
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        let _ = unsafe { list(Out::from(&mut buf)) };
        ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect()
    }

    fn fetch_subcommands(&self, parent: &str) -> Vec<String> {
        let Some(list) = self.list_subcommands else { return Vec::new() };
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        let _ = unsafe { list(&parent.into(), Out::from(&mut buf)) };
        ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect()
    }

    fn fetch_arg_spec(&self, path: &str, arg_index: i32) -> (i32, String) {
        use cli_core_types::ui::ui_field_kind as k;
        let Some(query) = self.arg_spec else { return (k::PLAIN, String::new()) };
        let mut spec: ManuallyDrop<safer_ffi::String> =
            ManuallyDrop::new(safer_ffi::String::from(String::new()));
        let _ = unsafe { query(&path.into(), &arg_index, Out::from(&mut spec)) };
        let row = ManuallyDrop::into_inner(spec).to_string();
        match row.split_once('|') {
            Some((kind, custom)) => (kind.trim().parse().unwrap_or(k::PLAIN), custom.to_string()),
            None => (k::NO_COMPLETION, String::new()),
        }
    }

    fn custom_candidates(
        &self,
        committed: &[String],
        arg_index: usize,
        prefix: &str,
    ) -> Vec<String> {
        let Some(complete) = self.complete_arg else { return Vec::new() };
        let argv: Vec<safer_ffi::String> = committed
            .iter()
            .cloned()
            .chain(std::iter::once(prefix.to_string()))
            .map(|s| s.into())
            .collect();
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        let _ = unsafe {
            complete(
                &safer_ffi::vec::Vec::from(argv),
                &(arg_index as i32),
                &prefix.into(),
                Out::from(&mut buf),
            )
        };
        ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect()
    }

    fn remote_candidates(&self, prefix: &str) -> Vec<String> {
        let Some(list_dir) = self.remote_list_dir else { return Vec::new() };
        let (parent, base) = split_path_prefix(prefix);
        let dir = parent.trim_end_matches('/').to_string();
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        let _ = list_dir(&dir.into(), Out::from(&mut buf));
        let entries: Vec<String> =
            ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect();
        entries
            .into_iter()
            .filter(|n| n.starts_with(base))
            .map(|n| format!("{parent}{n}"))
            .collect()
    }
}

/// 按前缀过滤候选；前缀为空时返回全量。
fn filter_prefix(items: Vec<String>, prefix: &str) -> Vec<String> {
    if prefix.is_empty() {
        return items;
    }
    items.into_iter().filter(|s| s.starts_with(prefix)).collect()
}

/// 把路径前缀拆成 `(父目录, 基名)`，与 TUI 口径一致。
fn split_path_prefix(prefix: &str) -> (&str, &str) {
    match prefix.rfind('/') {
        Some(i) => (&prefix[..=i], &prefix[i + 1..]),
        None => ("", prefix),
    }
}

/// 列举本机目录条目，按基名前缀过滤；目录条目补 `/` 后缀。
fn local_path_candidates(prefix: &str) -> Vec<String> {
    let (parent, base) = split_path_prefix(prefix);
    let base_dir = if parent.is_empty() {
        std::env::current_dir().unwrap_or_default()
    } else {
        std::path::PathBuf::from(parent)
    };
    let Ok(rd) = std::fs::read_dir(&base_dir) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with(base) {
            continue;
        }
        let suffix = if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) { "/" } else { "" };
        out.push(format!("{parent}{name}{suffix}"));
    }
    if base_dir.parent().is_some() && "..".starts_with(base) {
        out.push(format!("{parent}../"));
    }
    out
}

impl Hinter for ClapHelper {
    type Hint = String;

    fn hint(&self, _line: &str, _pos: usize, _ctx: &Context<'_>) -> Option<String> {
        None
    }
}

impl Highlighter for ClapHelper {}
impl Validator for ClapHelper {}

/// Human-readable branch label. When HEAD is detached (e.g. a CI checkout), the
/// short commit hash is shown instead of a bare "no branch".
fn branch_label_of(head_ref: Option<&str>, short_hash: Option<&str>) -> String {
    match head_ref {
        Some(r) => r.strip_prefix("refs/heads/").unwrap_or(r).to_string(),
        None => {
            short_hash.map(|h| format!("detached:{h}")).unwrap_or_else(|| "unknown".to_string())
        }
    }
}

fn branch_label() -> String {
    branch_label_of(built_info::GIT_HEAD_REF, built_info::GIT_COMMIT_HASH_SHORT)
}

pub(crate) fn welcome_text(b: bool) -> String {
    let mut s = format!(
        "{} {}({}) ({}, {}, {})",
        built_info::PKG_NAME,
        built_info::PKG_VERSION,
        built_info::PROFILE,
        branch_label(),
        built_info::GIT_COMMIT_HASH_SHORT.unwrap_or("unknown"),
        built_info::BUILT_TIME_UTC,
    );
    s.push_str(&format!("\n[{}] on {}", built_info::RUSTC_VERSION, built_info::CFG_OS));
    if b {
        s.push_str(&format!("\n{}", crate::tr("repl.welcome_tip")));
    }
    s
}

fn welcome(b: bool) {
    println!("{}", welcome_text(b));
}

pub(crate) fn build_info_text() -> String {
    format!(
        r"=== built::info ===
PKG_NAME: {}
PKG_VERSION: {}
TARGET: {}
HOST: {} ({})
PROFILE: {} (OPT_LEVEL: {})
RUSTC_VERSION: {}
BUILT_TIME_UTC: {}
GIT_BRANCH :{}
GIT_VERSION: {:?}
GIT_DIRTY: {:?}
GIT_COMMIT_HASH: {:?}
=== end of built::info ===",
        built_info::PKG_NAME,
        built_info::PKG_VERSION,
        built_info::TARGET,
        built_info::HOST,
        built_info::CFG_OS,
        built_info::PROFILE,
        built_info::OPT_LEVEL,
        built_info::RUSTC_VERSION,
        built_info::BUILT_TIME_UTC,
        branch_label(),
        built_info::GIT_VERSION.unwrap_or("unknown"),
        built_info::GIT_DIRTY.unwrap_or(false),
        built_info::GIT_COMMIT_HASH.unwrap_or("unknown"),
    )
}

fn build_info() {
    println!("{}", build_info_text());
}

pub(crate) fn copyright_text() -> String {
    "Copyright (c) 2026 HFunction2013. All Rights Reserved.".to_string()
}

fn print_copyright() {
    println!("{}", copyright_text());
}

pub(crate) fn license_text() -> String {
    include_str!("../../../LICENSE").to_string()
}

fn print_license() {
    println!("{}", license_text());
}

/// 随机一句 fortune；供 REPL 与 TUI 内置命令复用。
pub(crate) fn saying_text() -> Option<String> {
    rs_fortune::choose_fortune(FORTUNE_TEXT).map(|s| s.to_string())
}

/// 内置 / 常用命令帮助文本；供 REPL 终端输出与 TUI 帮助弹窗复用。
pub(crate) fn builtin_help_lines() -> Vec<String> {
    let t = crate::tr;
    vec![
        t("help.line1").to_string(),
        t("help.line2").to_string(),
        t("help.line3").to_string(),
        t("help.line4").to_string(),
        t("help.line5").to_string(),
    ]
}

fn sha256_hex<T: AsRef<[u8]>>(data: T) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data.as_ref());
    format!("{:x}", hasher.finalize())
}

fn print_banner(colored: &String) {
    print!("{colored}");
}

fn colorize_string(cfg: &Config, input: &str) -> io::Result<String> {
    let mut output = Vec::new();
    let mut printer = Printer::new(cfg, true, choose_color_mode(cfg), initial_offset(cfg.seed));

    printer.print_text(input, &mut output)?;
    printer.finalize(&mut output)?;

    let colored =
        String::from_utf8(output).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(colored)
}

struct AtExit;
impl Drop for AtExit {
    fn drop(&mut self) {
        #[cfg(not(debug_assertions))]
        let _ = execute!(stdout(), LeaveAlternateScreen, Show);
    }
}

type SetStartupStateFn = unsafe extern "C" fn(&i32) -> cli_core_types::Result;

/// Notify cli-core that startup rc/command execution is in progress (#172).
fn set_startup_state(on: bool) {
    let Some(lib) = try_get_cli_core() else { return };
    if let Ok(f) = unsafe { lib.get::<SetStartupStateFn>(b"set_startup_state") } {
        let flag = i32::from(on);
        let _ = unsafe { f(&flag) };
    }
}

fn prepare_startup() -> String {
    set_startup_state(true);
    // TODO: stub tasks.
    let t = crate::tr;
    let tasks: Vec<(String, u64)> = vec![
        (t("start.loading_config").to_string(), 10),
        (t("start.initializing_modules").to_string(), 10),
        (t("start.connecting_server").to_string(), 10),
        (t("start.verifying_assets").to_string(), 20),
        (t("start.starting_services").to_string(), 10),
    ];

    let total_target: u64 = tasks.iter().map(|(_, t)| t).sum();

    let running = Arc::new(AtomicBool::new(true));
    let running_anim = running.clone();

    let progress = Arc::new(AtomicU64::new(0));
    let progress_pb = progress.clone();

    let pb = Arc::new(ProgressBar::new(total_target));
    pb.set_style(
        ProgressStyle::default_bar()
            .template("{spinner:.green} {msg:.bold} [{bar:20.cyan/blue}] {pos:.yellow}/{len:.yellow} ({elapsed_precise}) {percent:.bold}%")
            .unwrap()
            .progress_chars("█▓▒░"),
    );

    let colored = Arc::new(Mutex::new(String::new()));
    let colored_anim = colored.clone();
    let pb_anim = pb.clone();
    let pb_task = pb;

    let anim_handle = thread::spawn(move || {
        let Ok(font) = FIGlet::standard() else { return };
        let Some(art) = font.convert("Terminal Chat") else { return };
        let mut rng = rand::thread_rng();
        let mut i: u64 = rng.r#gen();
        let freq = 10;
        let note = String::from(crate::tr("start.starting_note"));
        let mut cfg = Config { speed: 4000.0, ..Default::default() };
        let mut display = note.clone();

        while running_anim.load(Ordering::SeqCst) {
            cfg.seed = i;
            pb_anim.suspend(|| {
                let _ = execute!(stdout(), MoveTo(0, 0));
                if let Ok(result) = colorize_string(&cfg, &art.as_str()) {
                    *colored_anim.lock().unwrap() = result.clone();
                    println!("{result}");
                }
            });

            pb_anim.set_position(progress_pb.load(Ordering::Relaxed));

            thread::sleep(Duration::from_secs_f64(1.0 / 60.0));
            i = i.wrapping_add(1);

            if i.is_multiple_of(freq) {
                let pos = ((i / freq) as usize) % note.len();
                let mut chars: Vec<char> = note.chars().collect();
                if let Some(c) = chars.get_mut(pos)
                    && c.is_ascii_alphabetic()
                {
                    *c = if c.is_ascii_uppercase() {
                        c.to_ascii_lowercase()
                    } else {
                        c.to_ascii_uppercase()
                    };
                }
                display = chars.into_iter().collect();
            }
            println!("{display}");
        }
    });

    let task_handle = thread::spawn(move || {
        for (name, target) in tasks {
            pb_task.set_message(name);

            // TODO: run task stub.
            for _ in 0..target {
                thread::sleep(Duration::from_millis(50));
                progress.fetch_add(1, Ordering::SeqCst);
                pb_task.inc(1);
            }
        }

        pb_task.finish_with_message(crate::tr("start.all_systems_ready"));
        running.store(false, Ordering::SeqCst);
    });

    task_handle.join().unwrap();
    anim_handle.join().unwrap();

    set_startup_state(false);
    colored.lock().unwrap().clone()
}

/// 输出指定 shell 的补全脚本（bash/zsh/fish/powershell/elvish）。
/// 默认启动脚本内容：首行声明初始插件，随后显式挂载 `std` 命名空间。
const DEFAULT_RC: &str = "# Initial plugin = cli-standard\nnamespace load std\n";

/// 启动脚本路径：`~/.tcclirc` 与当前目录 `.tcclirc`，按此顺序执行。
/// Front end selected by the command-line flags: `--gui`, `--tui`, else REPL.
fn frontend_from_args() -> &'static str {
    if std::env::args().any(|a| a == "--gui") {
        "gui"
    } else if std::env::args().any(|a| a == "--tui") {
        "tui"
    } else {
        "repl"
    }
}

/// Whether a command's YAML `type` list includes `frontend`.
///
/// Mirrors the core `type` semantics: items are case-sensitive `repl`, `tui`,
/// `gui`, and `ui` (which matches both TUI and GUI). A missing/empty list or
/// one with no recognized item matches every front end.
fn command_type_allows(cmd: &serde_yaml::Value, frontend: &str) -> bool {
    let Some(ty) = cmd.as_mapping().and_then(|m| m.get("type")) else { return true };
    let Some(items) = ty.as_sequence() else { return true };
    if items.is_empty() {
        return true;
    }
    let mut mask = 0u8;
    for item in items {
        mask |= match item.as_str() {
            Some("repl") => 1,
            Some("tui") => 2,
            Some("gui") => 4,
            Some("ui") => 2 | 4,
            _ => 0,
        };
    }
    if mask == 0 {
        return true;
    }
    let bit = match frontend {
        "tui" => 2,
        "gui" => 4,
        _ => 1,
    };
    mask & bit != 0
}

fn retain_available_commands(commands: &mut Vec<serde_yaml::Value>, frontend: &str) {
    commands.retain_mut(|cmd| {
        if !command_type_allows(cmd, frontend) {
            return false;
        }
        if let Some(subs) = cmd
            .as_mapping_mut()
            .and_then(|m| m.get_mut("subcommands"))
            .and_then(|subs| subs.as_sequence_mut())
        {
            retain_available_commands(subs, frontend);
        }
        true
    });
}

/// Filter a plugin's `commands.yaml` for the host clap command tree so help
/// and completion in the REPL only expose commands available in `frontend`.
/// Falls back to the original text when the YAML has an unexpected shape.
fn filter_command_yaml_for_frontend(yaml: &str, frontend: &str) -> String {
    let Ok(mut doc) = serde_yaml::from_str::<serde_yaml::Value>(yaml) else {
        return yaml.to_string();
    };
    let Some(commands) = doc.get_mut("commands").and_then(|c| c.as_sequence_mut()) else {
        return yaml.to_string();
    };
    retain_available_commands(commands, frontend);
    serde_yaml::to_string(&doc).unwrap_or_else(|_| yaml.to_string())
}

fn rc_paths() -> Vec<std::path::PathBuf> {
    let mut paths = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        paths.push(std::path::PathBuf::from(home).join(".tcclirc"));
    }
    paths.push(std::path::PathBuf::from(".tcclirc"));
    paths
}

/// 首次启动时写入默认 `~/.tcclirc`，让 `std` 的挂载可见、可改。
fn ensure_default_rc() {
    let Some(user_rc) = rc_paths().first().cloned() else { return };
    if user_rc.exists() {
        return;
    }
    if let Some(parent) = user_rc.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let _ = std::fs::write(&user_rc, DEFAULT_RC);
}

/// 执行启动脚本。`namespace load|unload` 由 core 的挂载原语处理，其余整行交给
/// 命令路由；单行失败只报错并继续，不阻断启动。
/// Startup-script lines that should be executed: blank lines and `#` comments
/// are dropped, and each surviving line keeps its 1-based line number so a
/// failure can point back at the file. Lines are single commands; there is no
/// continuation syntax. A `--` style trailing comment is not supported either,
/// because `#` may be part of a command's own argument.
#[cfg(test)]
fn rc_commands(text: &str, mode: &str) -> Vec<(usize, String)> {
    rc::parse_commands(text, mode)
}

/// Set the core's front-end flags for rc execution (`gui` also enables the TUI
/// output buffering the GUI uses, matching `gui::imp::run`).
fn set_core_frontend_mode(frontend: &str) {
    let lib = get_cli_core();
    let set_tui: Option<host_api::SetTuiModeFn> =
        unsafe { lib.get(b"tc_cli_set_tui_mode\0") }.ok().map(|s| *s);
    let set_gui: Option<host_api::SetGuiModeFn> =
        unsafe { lib.get(b"tc_cli_set_gui_mode\0") }.ok().map(|s| *s);
    match frontend {
        "gui" => {
            if let Some(f) = set_tui {
                unsafe { f(true) };
            }
            if let Some(f) = set_gui {
                unsafe { f(true) };
            }
        }
        "tui" => {
            if let Some(f) = set_tui {
                unsafe { f(true) };
            }
        }
        _ => {}
    }
}

fn apply_rc_files(run_command: &Symbol<RunCommandFn>, mount_namespace: &Symbol<MountNamespaceFn>) {
    ensure_default_rc();
    set_startup_state(true);
    // `mode=tui` matches only the TUI, `mode=gui` only the GUI, and `mode=ui`
    // matches both windowed front ends.
    let mode = frontend_from_args();
    for path in rc_paths() {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let (commands, warnings) = rc::parse_commands_reporting(&text, mode);
        for (lineno, warning) in warnings {
            eprintln!("{}:{}: {warning}", path.display(), lineno);
        }
        for (lineno, line) in commands {
            let words: Vec<String> = split(&line).unwrap_or_else(|_| vec![line.clone()]);
            let res = match words.as_slice() {
                [ns, verb, target] if ns == "namespace" && verb == "load" => {
                    let r = mount_namespace(&target.clone().into());
                    if r.code != 0 {
                        Err(format!("namespace load {target}: {}", r.message))
                    } else {
                        Ok(())
                    }
                }
                _ => {
                    let argv: safer_ffi::vec::Vec<safer_ffi::String> =
                        words.iter().cloned().map(Into::into).collect::<Vec<_>>().into();
                    let r = run_command(&argv);
                    if r.code != 0 { Err(r.message.to_string()) } else { Ok(()) }
                }
            };
            if let Err(msg) = res {
                eprintln!("{}:{}: {} ({msg})", path.display(), lineno, line);
            }
        }
    }
    set_startup_state(false);
}

fn print_completions(cli: &Command, shell_name: &str) -> Result<(), String> {
    use clap_complete::Shell;
    let shell = match shell_name.to_ascii_lowercase().as_str() {
        "bash" => Shell::Bash,
        "zsh" => Shell::Zsh,
        "fish" => Shell::Fish,
        "powershell" | "ps" => Shell::PowerShell,
        "elvish" => Shell::Elvish,
        "" => return Err("usage: tc-cli completion <bash|zsh|fish|powershell|elvish>".into()),
        other => {
            return Err(format!(
                "unsupported shell `{other}` (use bash/zsh/fish/powershell/elvish)"
            ));
        }
    };
    let mut cmd = cli.clone();
    clap_complete::generate(shell, &mut cmd, "tc-cli", &mut io::stdout());
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    install_crash_feedback_hook();
    // 获取函数指针
    let run_command: Symbol<RunCommandFn> = unsafe { get_cli_core().get(b"run_command") }
        .map_err(|e| format!("Failed to find symbol 'run_command': {e}"))?;
    let get_all_plugins: Symbol<GetAllPluginsFn> =
        unsafe { get_cli_core().get(b"get_all_plugins") }
            .map_err(|e| format!("Failed to find symbol 'get_all_plugins': {e}"))?;
    let load_plugin: Symbol<LoadPluginFn> = unsafe { get_cli_core().get(b"load_plugin") }
        .map_err(|e| format!("Failed to find symbol 'load_plugin': {e}"))?;
    // 默认加载 cli-standard；失败时明确报错而不是静默忽略。
    let load_res = load_plugin(&"cli_standard".into());
    if load_res.success != 1 {
        eprintln!(
            "Failed to load cli_standard: exit_code={} msg={:?}",
            load_res.exit_code, load_res.msg
        );
    }

    // 启动脚本：先 `~/.tcclirc`，再当前目录 `.tcclirc`（后者覆盖前者）。
    // 插件代码只加载、不挂载；默认 rc 通过 `namespace load std` 显式挂载。
    let mount_namespace: Symbol<MountNamespaceFn> =
        unsafe { get_cli_core().get(b"mount_namespace") }
            .map_err(|e| format!("Failed to find symbol 'mount_namespace': {e}"))?;
    // Report the selected front end to cli-core before rc runs, so runtime `type`
    // gating in `run_command` sees the same front end the rc `#If` filter used.
    set_core_frontend_mode(frontend_from_args());
    apply_rc_files(&run_command, &mount_namespace);
    if std::env::args().any(|a| a == "--gui") {
        #[cfg(feature = "enable-gui")]
        {
            let wiring = tui::Wiring::load(get_cli_core())?;
            let auto_connect = std::env::args().any(|a| a == "--auto-connect");
            if let Err(e) = gui::launch(&wiring, auto_connect) {
                eprintln!("{e}");
                std::process::exit(1);
            }
            return Ok(());
        }
        #[cfg(not(feature = "enable-gui"))]
        {
            // Release builds say it plainly and localized; debug keeps the hint (#212).
            eprintln!("{}", frontend_msg::disabled("gui"));
            std::process::exit(1);
        }
    }

    #[cfg(unix)]
    unsafe {
        signal(SIGTSTP, libc::SIG_IGN);
    }
    install_ctrlc_handler();
    let _guard = AtExit;

    // Stub now. will make cli-core command part a module named std.
    // let cli = yaml2cmd::add_commands_from_yaml(include_str!("../../cli-core/commands.yaml"));
    let mut plugin_buf: ManuallyDrop<safer_ffi::vec::Vec<PluginMetadata>> =
        ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
    let _res = get_all_plugins(Out::from(&mut plugin_buf));
    let plugins: Vec<PluginMetadata> = ManuallyDrop::into_inner(plugin_buf).into();
    // `--auto-connect`：启动后自动连本地回环并补随机昵称（替代原先的 debug 隐式行为）。
    let auto_connect = std::env::args().any(|a| a == "--auto-connect");
    let mut cli = Command::new("tc-cli").no_binary_name(true);
    let frontend = frontend_from_args();
    let is_active: Option<Symbol<IsNamespaceActiveFn>> =
        unsafe { get_cli_core().get(b"is_namespace_active").ok() };
    let is_active_ref: Option<&IsNamespaceActiveFn> = is_active.as_deref();
    for plugin in &plugins {
        // 仅 namespace 已挂载的插件命令进入 clap 命令表；未挂载插件不参与命令解析 / 补全。
        let mounted = match is_active_ref {
            Some(f) => {
                let mut active: i32 = 0;
                let _ = f(&plugin.name, Out::from(&mut active));
                active == 1
            }
            None => true,
        };
        if mounted {
            let command_yaml =
                filter_command_yaml_for_frontend(&plugin.command_yaml.to_string(), frontend);
            cli = yaml2cmd::add_commands_from_yaml(&command_yaml, &cli);
        }
    }

    // `tc-cli completion <shell>`：输出 shell 补全脚本（供 bash/zsh/fish 等 source）。
    // 放在 banner 之前，保证输出纯补全脚本、不被启动画面污染。
    {
        let argv: Vec<String> = std::env::args().collect();
        if argv.get(1).map(|s| s.as_str()) == Some("completion") {
            let name = argv.get(2).map(|s| s.as_str()).unwrap_or("");
            match print_completions(&cli, name) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(2);
                }
            }
        }
    }

    // `tc-cli --tui`：edit-tui 框架的全屏聊天界面。
    if std::env::args().any(|a| a == "--tui") {
        let wiring = tui::Wiring::load(get_cli_core())?;
        register_terminal_hooks(
            tui_terminal_suspend as *const (),
            tui_terminal_resume as *const (),
        );
        return tui::run(&wiring, auto_connect).map_err(|e| e.into());
    }

    #[cfg(not(debug_assertions))]
    execute!(stdout(), EnterAlternateScreen)?;
    execute!(stdout(), Hide)?;
    register_terminal_hooks(repl_terminal_suspend as *const (), repl_terminal_resume as *const ());
    let colored = prepare_startup();
    execute!(stdout(), Show)?;
    // 上次崩溃保留的反馈报告：提示用户确认（#184）。
    report_pending_feedback();

    // 拉取已注册选项 key 快照（符号缺失时的回退）；同时保留符号供补全时实时拉取。
    let registered_options_sym: Option<Symbol<tui::GetRegisteredOptionsFn>> =
        unsafe { get_cli_core().get(b"get_registered_options") }.ok();
    let registered_options: Vec<String> = registered_options_sym
        .as_deref()
        .map(|sym| {
            let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
                ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
            let _ = unsafe { sym(Out::from(&mut buf)) };
            ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect()
        })
        .unwrap_or_default();
    let option_values_sym: Option<Symbol<tui::GetOptionValuesFn>> =
        unsafe { get_cli_core().get(b"get_option_values") }.ok();
    // 命令表 / 子命令 / 参数规格 / 自定义概念补全转发为可选符号：缺失时对应补全退化。
    let list_commands: Option<Symbol<tui::ListCommandsFn>> =
        unsafe { get_cli_core().get(b"list_commands") }.ok();
    let list_subcommands: Option<Symbol<tui::ListSubcommandsFn>> =
        unsafe { get_cli_core().get(b"list_subcommands") }.ok();
    let arg_spec: Option<Symbol<tui::ArgSpecFn>> = unsafe { get_cli_core().get(b"arg_spec") }.ok();
    let complete_arg: Option<Symbol<tui::CompleteArgHostFn>> =
        unsafe { get_cli_core().get(b"complete_arg") }.ok();
    let remote_list_dir: Option<Symbol<ListRemoteDirFn>> =
        unsafe { get_cli_core().get(b"remote_list_dir") }.ok();

    // 插件快照 `(name, command_namespace)`，供插件名 / 命名空间参数位置补全。
    let plugin_snapshot: Vec<(String, String)> =
        plugins.iter().map(|p| (p.name.to_string(), p.command_name.to_string())).collect();

    let helper = ClapHelper {
        cli: cli.clone(),
        options: registered_options,
        plugins: plugin_snapshot,
        list_commands: list_commands.as_deref().copied(),
        list_subcommands: list_subcommands.as_deref().copied(),
        arg_spec: arg_spec.as_deref().copied(),
        complete_arg: complete_arg.as_deref().copied(),
        remote_list_dir: remote_list_dir.as_deref().copied(),
        get_all_plugins: Some(*get_all_plugins),
        get_registered_options: registered_options_sym.as_deref().copied(),
        get_option_values: option_values_sym.as_deref().copied(),
    };
    let mut rl = Editor::<ClapHelper, _>::new()?;
    rl.set_helper(Some(helper));
    // Ctrl+Z / Ctrl+Y undo & redo on the REPL prompt (#215); the TUI and GUI get
    // theirs from their own text widgets.
    let _prompt_undo = prompt_keys::install(&mut rl);
    // 命令历史落盘 `.tcclihistory`：启动时灌入 rustyline，提交时追加；TUI 与 GUI
    // 走同一个文件，三种前端的 `history` 输出一致（#192）。PORTABLE 决定目录归属，
    // HISTORY_FILE 显式指定路径（#198）。每次进入提示符前重算，`setg` 即时生效。
    let get_global: Option<Symbol<host_api::GetOptionFn>> =
        unsafe { get_cli_core().get(b"get_global_option\0") }.ok();
    let resolve_history_file = || {
        let portable = get_global
            .as_deref()
            .map(|sym| crate::history::truthy(&tui::opt_get_effective(None, sym, "PORTABLE")))
            .unwrap_or(false);
        let file = get_global
            .as_deref()
            .map(|sym| tui::opt_get_effective(None, sym, "HISTORY_FILE"))
            .unwrap_or_default();
        crate::history::path(portable, Some(file.as_str()))
    };
    let mut history_file = resolve_history_file();
    for line in crate::history::load(&history_file) {
        let _ = rl.add_history_entry(line);
    }
    // 异步推送显示：tty 下用 rustyline 的 ExternalPrinter（在输入行上方打印，
    // 保留已输入内容、不打断输入）；管道/重定向下退化到 stdout 直接打印。
    // 队列在宿主 cli_core（单实例），由 cli_core 的 tc_cli_push_drain 取走。
    let core_lib = get_cli_core();
    let take_pushes: Symbol<PushDrainFn> = unsafe { core_lib.get(b"tc_cli_push_drain") }
        .map_err(|e| format!("Failed to find symbol 'tc_cli_push_drain': {e}"))?;
    // 可选：事件唤醒等待；旧核心无此符号时退化为固定间隔轮询。
    let push_wait: Option<PushWaitFn> =
        unsafe { core_lib.get(b"tc_cli_push_wait").ok().map(|sym| *sym) };
    if io::stdout().is_terminal() {
        let mut printer = rl.create_external_printer()?;
        thread::spawn(move || {
            loop {
                match push_wait {
                    Some(wait) => {
                        let _ = unsafe { wait(200) };
                    }
                    None => thread::sleep(Duration::from_millis(150)),
                }
                let texts: Vec<safer_ffi::String> = unsafe { take_pushes() }.into();
                for t in texts {
                    let _ = printer.print(t.to_string());
                }
            }
        });
    } else {
        thread::spawn(move || {
            loop {
                match push_wait {
                    Some(wait) => {
                        let _ = unsafe { wait(200) };
                    }
                    None => thread::sleep(Duration::from_millis(150)),
                }
                let texts: Vec<safer_ffi::String> = unsafe { take_pushes() }.into();
                for t in texts {
                    println!("{t}");
                }
            }
        });
    }
    rl.clear_screen()?;
    print_banner(&colored);
    welcome(true);

    // 后台命令 worker：命令在独立线程串行执行，主线程（readline）不被阻塞命令卡住；
    // 命令输出由插件经 `print_content` 直接写终端，错误结果在此回打。单命令串行槽位，
    // 避免并发 FFI / 连接竞争。
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<Vec<String>>();
    let cmd_running = Arc::new(AtomicBool::new(false));
    {
        let cmd_running_w = cmd_running.clone();
        let run_cmd_fn: RunCommandFn = *run_command;
        thread::spawn(move || {
            while let Ok(argv) = cmd_rx.recv() {
                cmd_running_w.store(true, Ordering::SeqCst);
                let args_ffi: safer_ffi::vec::Vec<safer_ffi::String> =
                    argv.iter().map(|s| s.as_str().into()).collect::<Vec<_>>().into();
                let result = run_cmd_fn(&args_ffi);
                if result.code != 0 {
                    eprintln!("{}", result.message);
                }
                cmd_running_w.store(false, Ordering::SeqCst);
                // 硬重启：命令请求重启后在此 worker 线程自拉起新进程并退出。
                if let Ok(take_restart) =
                    unsafe { get_cli_core().get::<TakeRestartFn>(b"take_hard_restart_request") }
                    && take_restart() == 1
                {
                    respawn_self();
                }
            }
        });
    }

    // `--auto-connect`：进入 REPL 前补发连接种子（缺省回环 + 随机昵称 + connect）。
    if auto_connect {
        let get_global: Option<Symbol<tui::GetOptionFn>> =
            unsafe { get_cli_core().get(b"get_global_option").ok() };
        let server = get_global
            .as_deref()
            .map(|g| tui::opt_get_effective(None, g, "SERVER"))
            .unwrap_or_default();
        let username = get_global
            .as_deref()
            .map(|g| tui::opt_get_effective(None, g, "USERNAME"))
            .unwrap_or_default();
        for argv in tui::seed_argv(&server, &username) {
            let _ = cmd_tx.send(argv);
        }
    }

    // 命令执行期间键入的内容（#196）：完成的行在这里排队，半行留给下一次提示符预填。
    let mut pending = typeahead::PendingInput::default();
    // 全局选项读取（#209 输入路由：PREFER_NAKED_COMMANDS）。
    let get_global_opt: Option<Symbol<tui::GetOptionFn>> =
        unsafe { get_cli_core().get(b"get_global_option").ok() };
    loop {
        // 检查到期的本地调度任务（schedule / schedule_msg）
        let _ = tasks::check_and_run(&run_command);
        // `setg HISTORY_FILE` / `setg PORTABLE` 可能改了历史文件（#198）：跟随换文件，
        // 把 rustyline 的历史同步成新文件内容。
        let wanted_history = resolve_history_file();
        if wanted_history != history_file {
            history_file = wanted_history;
            let _ = rl.clear_history();
            for line in crate::history::load(&history_file) {
                let _ = rl.add_history_entry(line);
            }
        }
        // 通知不再每轮轮询：由后台推送线程异步接收并显示在输入行上方。
        let mut pre_echoed = false;
        let read = if let Some(queued) = pending.pop_line() {
            // 命令跑完前排队的整行：补打提示符回显，走与正常提交相同的流程。
            println!("{}", repl_echo_line(&queued));
            pre_echoed = true;
            Ok(queued)
        } else if pending.has_partial() {
            let partial = pending.take_partial();
            rl.readline_with_initial("tc> ", (&partial, ""))
        } else {
            rl.readline("tc> ")
        };
        let input = match read {
            Ok(line) => line,
            Err(ReadlineError::Interrupted) => {
                println!("^C");
                continue;
            }
            Err(ReadlineError::Eof) => {
                println!("{}", crate::tr("repl.bye"));
                break;
            }
            Err(err) => {
                eprintln!("Readline error: {err}");
                break;
            }
        };

        let input = input.trim();
        if input.is_empty() {
            continue;
        }
        if sha256_hex(input).as_str()
            == "6ac3c336e4094835293a3fed8a4b5fedde1b5e2626d9838fed50693bba00af0e"
        {
            println!(
                "{}",
                String::from_utf8_lossy(
                    &general_purpose::STANDARD.decode("ZnVjayB5b3UgdG9vLCBidWRkeS4=").unwrap()
                )
            );
            continue;
        }
        if !crate::history::is_history_builtin(input) {
            rl.add_history_entry(input)?;
            crate::history::append(&history_file, input);
        }
        // TTY 下 rustyline 已在终端留下 `tc> <输入>` 行，不再重复回显；
        // 管道 / 重定向下 rustyline 不渲染提示符，补打一行保持口径一致。
        // 排队回放的行已在上面补过回显，不再打第二遍。
        if !io::stdout().is_terminal() && !pre_echoed {
            println!("{}", repl_echo_line(input));
        }
        // #209：按 PREFER_NAKED_COMMANDS 决定这一行是命令还是字面消息。
        let prefer_naked = get_global_opt
            .as_deref()
            .map(|g| tui::is_truthy(&tui::opt_get_effective(None, g, "PREFER_NAKED_COMMANDS")))
            .unwrap_or(false);
        let (literal_message, command_line) = match input_route::route_input(input, prefer_naked) {
            Some(input_route::Routed::Message(text)) => (true, text),
            Some(input_route::Routed::Command(cmd)) => (false, cmd),
            None => continue,
        };
        if !literal_message {
            match command_line.as_str() {
                "exit" | "quit" | "q" => {
                    println!("{}", crate::tr("repl.bye"));
                    break;
                }
                "clear" => {
                    let _ = rl.clear_screen();
                    continue;
                }
                "copyright" => {
                    print_copyright();
                    continue;
                }
                "license" => {
                    print_license();
                    continue;
                }
                "version" => {
                    welcome(false);
                    continue;
                }
                "build_info" => {
                    build_info();
                    continue;
                }
                "about" => {
                    println!("{}", welcome_text(false));
                    println!();
                    println!("{}", build_info_text());
                    continue;
                }
                "help" => {
                    for line in builtin_help_lines() {
                        println!("{line}");
                    }
                    continue;
                }
                _ if command_line == "history" || command_line.starts_with("history ") => {
                    // 参数按 shell 规则切词，关键字可带空格（`history search msg hi`，#197）。
                    let tokens: Vec<String> =
                        shell_words::split(&command_line).unwrap_or_else(|_| {
                            command_line.split_whitespace().map(String::from).collect()
                        });
                    match crate::history::parse_query(&tokens[1..]) {
                        Some(crate::history::Query::Clear) => {
                            // `history clear` 同时抹掉内存（rustyline）与文件，二者不能只清一边。
                            crate::history::clear(&history_file);
                            rl.clear_history()?;
                            println!("{}", crate::tr("history.cleared"));
                        }
                        Some(query) => {
                            let lines = crate::history::load(&history_file);
                            let rows = crate::history::rows(&lines, &query);
                            if !rows.is_empty() {
                                for row in rows {
                                    println!("{row}");
                                }
                            } else if lines.is_empty() {
                                println!("{}", crate::tr("history.empty"));
                            } else {
                                println!("{}", crate::tr("history.no_match"));
                            }
                        }
                        None => eprintln!("{}", crate::tr("history.usage")),
                    }
                    continue;
                }
                "coffee" => {
                    println!(
                        r"                  ( (
                   ) )
                 ........
                 |      |]
                 \      /
                  `----'
Because everyone deserves a good cup of coffee."
                    );
                    continue;
                }
                "banner" => {
                    print_banner(&colored);
                    continue;
                }
                "train" => {
                    let _ = sl::run_sl();
                    rl.clear_screen()?;
                    continue;
                }
                "saying" => {
                    match saying_text() {
                        Some(msg) => println!("{msg}"),
                        None => eprintln!("{}", crate::tr("repl.saying_error")),
                    }
                    continue;
                }
                _ => {}
            }
        }

        let args = if literal_message {
            // 字面消息：交给初始插件（cli-standard）的默认动作——发到当前频点全体。
            input_route::message_argv(command_line)
        } else {
            match shell_words::split(&command_line) {
                Ok(args) => args,
                Err(e) => {
                    eprintln!("Parse error: {e}");
                    continue;
                }
            }
        };

        // 投递到后台 worker 线程执行；单命令串行槽位，上一条命令未跑完则提示等待，
        // 避免并发 FFI / 连接竞争。
        if cmd_running.load(Ordering::SeqCst) {
            eprintln!("{}", crate::tr("repl.prev_still_running"));
            continue;
        }
        // 先占槽位再投递：worker 会在收下命令后立刻置位，但这里若留出窗口，
        // 主线程可能抢在 worker 前面回到 readline、把 `tc> ` 画出来，随后插件
        // 直写的输出就插进提示符行中间。
        cmd_running.store(true, Ordering::SeqCst);
        if cmd_tx.send(args).is_err() {
            cmd_running.store(false, Ordering::SeqCst);
            eprintln!("{}", crate::tr("repl.worker_unavailable"));
            continue;
        }
        // 等命令跑完再回到提示符：插件输出是直写终端的，提示符已画出的情况下
        // 会出现「输出压在已输入字符中间」。串行槽位本就不接受第二条命令，
        // 所以等价于用户必须等待；把等待显式化后输出顺序才是可靠的。
        // 等待期间的键入不能丢（#196）：tty 下切到无回显非规范模式收字节进
        // 排队缓冲，命令结束后按序回放；半行交给下一次提示符预填。
        let capture = typeahead::Capture::start();
        let mut typed: Vec<u8> = Vec::new();
        while cmd_running.load(Ordering::SeqCst) {
            match &capture {
                Some(c) => {
                    typed.clear();
                    c.read(10, &mut typed);
                }
                None => thread::sleep(Duration::from_millis(5)),
            }
            if !typed.is_empty() {
                pending.feed(&typed);
            }
        }
        if let Some(c) = &capture {
            // 收尾再取一次：命令刚好结束时已经按下的字节也归入排队。
            typed.clear();
            c.read(0, &mut typed);
            if !typed.is_empty() {
                pending.feed(&typed);
            }
        }
        drop(capture);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rc_commands_skips_blanks_and_comments_but_keeps_numbers() {
        let text = "# terminal_chat startup commands\n\nnamespace load std\n   \n  # indented comment\nstatus busy\n";
        let lines = rc_commands(text, "repl");
        assert_eq!(
            lines,
            vec![(3, "namespace load std".to_string()), (6, "status busy".to_string())]
        );
    }

    #[test]
    fn rc_commands_rejects_continuations_and_trailing_comments() {
        // No continuation syntax: a trailing backslash stays part of the command.
        let lines = rc_commands(
            "say hi \\
say bye
status away # not a comment
",
            "repl",
        );
        assert_eq!(lines[0].1, "say hi \\");
        assert_eq!(lines[1].1, "say bye");
        assert_eq!(lines[2].1, "status away # not a comment");
    }

    #[test]
    fn command_yaml_is_filtered_for_the_active_frontend() {
        let yaml = r#"commands:
  - name: repl-only
    type: [repl]
  - name: tui-only
    type: [tui]
  - name: gui-only
    type: [gui]
  - name: windowed
    type: [ui]
    subcommands:
      - name: inner
      - name: repl-inner
        type: [repl]
  - name: everywhere
"#;
        let has = |doc: &str, name: &str| doc.contains(&format!("name: {name}"));
        let repl = filter_command_yaml_for_frontend(yaml, "repl");
        assert!(has(&repl, "repl-only") && has(&repl, "everywhere"), "{repl}");
        assert!(
            !has(&repl, "tui-only") && !has(&repl, "gui-only") && !has(&repl, "windowed"),
            "{repl}"
        );
        let tui = filter_command_yaml_for_frontend(yaml, "tui");
        assert!(has(&tui, "tui-only") && has(&tui, "windowed") && has(&tui, "inner"), "{tui}");
        assert!(!has(&tui, "repl-inner"), "repl-only subcommand removed: {tui}");
        assert!(!has(&tui, "gui-only") && !has(&tui, "repl-only"), "{tui}");
        let gui = filter_command_yaml_for_frontend(yaml, "gui");
        assert!(has(&gui, "gui-only") && has(&gui, "windowed") && has(&gui, "inner"), "{gui}");
        assert!(!has(&gui, "tui-only") && !has(&gui, "repl-only"), "{gui}");
        let parsed: serde_yaml::Value = serde_yaml::from_str(&repl).unwrap();
        assert!(parsed.get("commands").and_then(|c| c.as_sequence()).is_some());
    }

    #[test]
    fn i18n_lookup_en_zh_and_fallback() {
        use crate::i18n::{Lang, t_lang};
        assert_eq!(t_lang(Lang::En, "menu.file"), "File");
        assert_eq!(t_lang(Lang::ZhCn, "menu.file"), "文件");
        // Unknown key resolves to the generic fallback; the key is never echoed back.
        assert_eq!(t_lang(Lang::En, "no.such.key"), "(message unavailable)");
        assert_eq!(t_lang(Lang::ZhCn, "no.such.key"), "（消息不可用）");
    }

    static STUB_CMDS: Mutex<Vec<String>> = Mutex::new(Vec::new());
    static STUB_SPEC: Mutex<Vec<(String, i32, i32, String)>> = Mutex::new(Vec::new());
    static STUB_CUSTOM: Mutex<Vec<String>> = Mutex::new(Vec::new());
    static STUB_OPTIONS: Mutex<Vec<String>> = Mutex::new(Vec::new());
    static STUB_OPTION_VALUE_ROWS: Mutex<Vec<(String, Vec<String>)>> = Mutex::new(Vec::new());

    unsafe extern "C" fn stub_list_commands(
        out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
    ) -> cli_core_types::Result {
        let rows: Vec<safer_ffi::String> =
            STUB_CMDS.lock().unwrap().iter().map(|s| s.clone().into()).collect();
        out.write(rows.into());
        cli_core_types::Result::success()
    }
    const STUB_LIST_COMMANDS: tui::ListCommandsFn = stub_list_commands;

    unsafe extern "C" fn stub_arg_spec(
        path: &safer_ffi::String,
        arg_index: &i32,
        out: Out<'_, safer_ffi::String>,
    ) -> cli_core_types::Result {
        let table = STUB_SPEC.lock().unwrap().clone();
        let parts: Vec<&str> = path.split_whitespace().collect();
        let mut best: Option<(String, usize)> = None;
        for entry in &table {
            let key_parts: Vec<&str> = entry.0.split_whitespace().collect();
            if parts.starts_with(&key_parts[..]) {
                match &best {
                    Some((_, d)) if *d >= key_parts.len() => {}
                    _ => best = Some((entry.0.clone(), key_parts.len())),
                }
            }
        }
        let row = match best {
            Some((key, depth)) => {
                let param = arg_index - depth as i32 + 1;
                table
                    .iter()
                    .find(|(p, i, _, _)| p == &key && *i == param)
                    .map(|(_, _, k, c)| format!("{k}|{c}"))
                    .unwrap_or_else(|| "8|".to_string())
            }
            None => "8|".to_string(),
        };
        out.write(row.into());
        cli_core_types::Result::success()
    }
    const STUB_ARG_SPEC: tui::ArgSpecFn = stub_arg_spec;

    unsafe extern "C" fn stub_complete_arg(
        _argv: &safer_ffi::Vec<safer_ffi::String>,
        _arg_index: &i32,
        prefix: &safer_ffi::String,
        out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
    ) -> cli_core_types::Result {
        let needle = prefix.to_string();
        let rows: Vec<safer_ffi::String> = STUB_CUSTOM
            .lock()
            .unwrap()
            .iter()
            .cloned()
            .filter(|s| s.starts_with(&needle))
            .map(|s| s.into())
            .collect();
        out.write(rows.into());
        cli_core_types::Result::success()
    }
    const STUB_COMPLETE_ARG: tui::CompleteArgHostFn = stub_complete_arg;

    unsafe extern "C" fn stub_registered_options(
        out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
    ) -> cli_core_types::Result {
        let rows: Vec<safer_ffi::String> =
            STUB_OPTIONS.lock().unwrap().iter().map(|s| s.clone().into()).collect();
        out.write(rows.into());
        cli_core_types::Result::success()
    }
    const STUB_REG_OPTIONS: tui::GetRegisteredOptionsFn = stub_registered_options;

    unsafe extern "C" fn stub_option_values(
        key: &safer_ffi::String,
        out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
    ) -> cli_core_types::Result {
        let needle = key.trim().to_uppercase();
        let values: Vec<String> = STUB_OPTION_VALUE_ROWS
            .lock()
            .unwrap()
            .iter()
            .find(|(k, _)| k.to_uppercase() == needle)
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        let rows: Vec<safer_ffi::String> = values.into_iter().map(|s| s.into()).collect();
        out.write(rows.into());
        cli_core_types::Result::success()
    }
    const STUB_OPTION_VALUES: tui::GetOptionValuesFn = stub_option_values;

    fn stub_helper() -> ClapHelper {
        ClapHelper {
            cli: Command::new("tc-cli").no_binary_name(true),
            options: Vec::new(),
            plugins: Vec::new(),
            list_commands: Some(STUB_LIST_COMMANDS),
            list_subcommands: None,
            arg_spec: Some(STUB_ARG_SPEC),
            complete_arg: Some(STUB_COMPLETE_ARG),
            remote_list_dir: None,
            get_all_plugins: None,
            get_registered_options: Some(STUB_REG_OPTIONS),
            get_option_values: Some(STUB_OPTION_VALUES),
        }
    }

    #[test]
    fn repl_command_names_come_from_core_table() {
        *STUB_CMDS.lock().unwrap() = vec!["msg".into(), "ls".into()];
        let h = stub_helper();
        assert_eq!(h.core_candidates(&[], 0, "m"), vec!["msg".to_string()]);
        assert_eq!(h.core_candidates(&[], 0, ""), vec!["msg", "ls"]);
    }

    #[test]
    fn repl_plugin_arg_uses_plugin_snapshot() {
        *STUB_SPEC.lock().unwrap() = vec![("plugin load".into(), 1, 6, String::new())];
        let mut h = stub_helper();
        h.plugins = vec![("cli-standard".into(), "std".into())];
        assert_eq!(
            h.core_candidates(&["plugin".to_string(), "load".to_string()], 2, "cli"),
            vec!["cli-standard".to_string()]
        );
    }

    #[test]
    fn repl_custom_arg_routes_to_plugin_callback() {
        *STUB_SPEC.lock().unwrap() = vec![("do thing".into(), 1, 0, "USER".into())];
        *STUB_CUSTOM.lock().unwrap() = vec!["alice".into(), "bob".into()];
        let h = stub_helper();
        assert_eq!(
            h.core_candidates(&["do".to_string(), "thing".to_string()], 2, "a"),
            vec!["alice".to_string()]
        );
    }

    #[test]
    fn repl_option_value_completes_registered_key_candidates() {
        *STUB_OPTIONS.lock().unwrap() = vec!["LANGUAGE".into(), "PREFER_COMMAND_LINE".into()];
        *STUB_OPTION_VALUE_ROWS.lock().unwrap() = vec![
            (
                "LANGUAGE".into(),
                vec!["en-us".into(), "zh-cn".into(), "zh-tw".into(), "ja-jp".into()],
            ),
            ("PREFER_COMMAND_LINE".into(), vec!["yes".into(), "no".into()]),
        ];
        let h = stub_helper();
        // 值位置：已注册 LANGUAGE 返回语言码候选，按前缀过滤。
        assert_eq!(
            h.core_candidates(&["setg".into(), "LANGUAGE".into()], 2, "zh"),
            vec!["zh-cn".to_string(), "zh-tw".to_string()]
        );
        // 未注册 key 不进入值位置补全。
        assert!(h.core_candidates(&["setg".into(), "SERVER".into()], 2, "127").is_empty());
    }
    #[test]
    fn option_candidates_match_prefix_case_insensitive() {
        let opts = vec!["SERVER".into(), "PORT".into(), "PREFER_COMMAND_LINE".into()];
        let c = option_candidates(&opts, Some("set"), 1, "pre");
        assert_eq!(c, vec!["PREFER_COMMAND_LINE".to_string()]);
    }

    #[test]
    fn option_candidates_empty_wrong_command_or_position() {
        let opts = vec!["SERVER".into()];
        // 非选项命令不补全选项 key。
        assert!(option_candidates(&opts, Some("msg"), 1, "se").is_empty());
        // 第 2 参（值位置）不补全选项 key。
        assert!(option_candidates(&opts, Some("set"), 2, "se").is_empty());
        // 无命令首词时不补全。
        assert!(option_candidates(&opts, None, 1, "se").is_empty());
    }

    #[test]
    fn repl_echo_line_prefixes_command() {
        assert_eq!(repl_echo_line("unload plugin cli-standard"), "tc> unload plugin cli-standard");
    }

    #[test]
    fn branch_label_strips_prefix_and_falls_back_to_detached_hash() {
        assert_eq!(branch_label_of(Some("refs/heads/main"), Some("897f7d5")), "main");
        assert_eq!(branch_label_of(Some("refs/tags/v1"), Some("897f7d5")), "refs/tags/v1");
        assert_eq!(branch_label_of(None, Some("897f7d5")), "detached:897f7d5");
        assert_eq!(branch_label_of(None, None), "unknown");
    }
}
