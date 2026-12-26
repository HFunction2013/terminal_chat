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

/// 构造 REPL 命令回显行，对齐 TUI 的 `tc/ <cmd>` 口径。
fn repl_echo_line(input: &str) -> String {
    format!("tc/ {input}")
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
