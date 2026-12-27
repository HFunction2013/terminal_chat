/// 后台命令完成后回传 UI 线程的结果。
pub(crate) struct JobResult {
    code: i32,
    message: String,
    argv: Vec<String>,
    /// 该作业是否为后台回填型静默刷新；完成回调据此决定结果消息是否回显。
    silent: bool,
}

/// 常驻命令 worker 的共享句柄。
///
/// 命令在后台线程串行执行（同一时刻只跑一个，避免并发 FFI / 连接竞争），
/// UI 线程只投递 argv、每帧取回实时输出与完成结果，不再被阻塞命令卡住。
#[derive(Clone)]
pub(crate) struct CommandWorker {
    tx: Sender<(Vec<String>, bool)>,
    running: Arc<AtomicBool>,
    result: Arc<Mutex<Option<JobResult>>>,
    /// 当前 / 最近一次提交作业是否为静默回填；跟随作业流，作业完成后不复位，
    /// 直到下一次 submit 覆盖。避免全局单值被相邻作业的完成回调过早翻转。
    silent: Arc<AtomicBool>,
}

impl CommandWorker {
    /// 启动常驻 worker 线程；`run_command` 为裸 FFI 函数指针副本（`Send`/`Copy`）。
    fn spawn(run_command: RunCommandFn) -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<(Vec<String>, bool)>();
        let running = Arc::new(AtomicBool::new(false));
        let result = Arc::new(Mutex::new(None));
        let silent = Arc::new(AtomicBool::new(false));
        let running_w = running.clone();
        let result_w = result.clone();
        thread::spawn(move || {
            while let Ok((argv, silent_flag)) = rx.recv() {
                running_w.store(true, Ordering::SeqCst);
                let args_ffi: safer_ffi::vec::Vec<safer_ffi::String> =
                    argv.iter().map(|s| s.as_str().into()).collect::<Vec<_>>().into();
                let res = run_command(&args_ffi);
                *result_w.lock().unwrap() = Some(JobResult {
                    code: res.code,
                    message: res.message.to_string(),
                    argv,
                    silent: silent_flag,
                });
                running_w.store(false, Ordering::SeqCst);
                // 硬重启：命令请求重启后在此 worker 线程自拉起新进程并退出。
                if let Ok(take_restart) = unsafe {
                    crate::get_cli_core().get::<crate::TakeRestartFn>(b"take_hard_restart_request")
                } && take_restart() == 1
                {
                    crate::respawn_self();
                }
            }
        });
        Self { tx, running, result, silent }
    }

    fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// 投递待执行命令；`silent` 标记该作业是否为后台回填型刷新。
    fn submit(&self, argv: Vec<String>, silent: bool) {
        self.silent.store(silent, Ordering::SeqCst);
        let _ = self.tx.send((argv, silent));
    }

    /// 当前 / 最近作业是否静默回填（供实时输出回流判定回显归属）。
    fn is_silent(&self) -> bool {
        self.silent.load(Ordering::SeqCst)
    }

    fn take_result(&self) -> Option<JobResult> {
        self.result.lock().unwrap().take()
    }
}

#[cfg(target_pointer_width = "32")]
const SCRATCH_ARENA_CAPACITY: usize = 128 * MEBI;
#[cfg(target_pointer_width = "64")]
const SCRATCH_ARENA_CAPACITY: usize = 512 * MEBI;

/// 聊天记录行的着色类别。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineKind {
    /// 命令回显（用户输入）。
    Cmd,
    /// 服务端推送。
    Push,
    /// 系统提示 / 本地状态。
    System,
    /// 命令结果或错误。
    Result,
}

impl LineKind {
    fn color(self) -> IndexedColor {
        match self {
            LineKind::Cmd => IndexedColor::Cyan,
            LineKind::Push => IndexedColor::Yellow,
            LineKind::System => IndexedColor::BrightBlack,
            LineKind::Result => IndexedColor::Green,
        }
    }
}

pub(crate) struct ChatLine {
    pub(crate) text: String,
    pub(crate) kind: LineKind,
}

/// 侧栏会话快照：一条当前或后台 freq 会话。
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct SessionEntry {
    pub(crate) name: String,
    pub(crate) current: bool,
}

/// 侧栏插件快照：已加载插件的插件名与其命令命名空间。
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PluginEntry {
    pub(crate) name: String,
    pub(crate) namespace: String,
    /// namespace 是否已挂载（命令可路由 / 可补全）；决定次行命名空间后是否标 `*`。
    pub(crate) active: bool,
}

/// 菜单项动作。
#[derive(Clone)]
pub(crate) enum Action {
    /// 直接执行 argv。
    Run(Vec<String>),
    /// 弹出参数表单收集参数；`PREFER_COMMAND_LINE` 为真时退回输入框预填。
    Form(Box<FormSpec>),
}

/// 表单中的一个输入字段。
#[derive(Clone)]
pub(crate) struct FormField {
    /// 输入提示，如 `Frequency ID:`。
    pub(crate) label: String,
    /// 必填：为空时不允许进入下一阶段。
    pub(crate) required: bool,
    /// 密码字段：界面以 `*` 掩码回显，缓冲内仍为明文。
    pub(crate) secret: bool,
    /// 字段类别：决定补全候选来源（命令名 / 成员 / 远端路径 / 本地路径）。
    pub(crate) kind: FieldKind,
    /// 自动生成表单使用的命令行选项名（如 `--target`）；空串表示位置参数。
    pub(crate) flag: String,
    /// 是否把空白分隔的多值拆成多个 argv 参数。
    pub(crate) split: bool,
}

/// 输入字段的补全类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldKind {
    /// 自由文本 / 命令名（默认，不做语义补全）。
    Plain,
    /// 成员名（用户 / 频点内用户名）。
    Member,
    /// 远端路径（经插件 RPC 列举服务端目录）。
    RemotePath,
    /// 本地路径（直接读本机当前目录）。
    LocalPath,
    /// 已注册选项 key（set/setg/get/getg/unset/unsetg 的参数位置）。
    OptionKey,
    /// 已注册选项的值位置：按该 key 的静态枚举类别取候选（语言码 / yes-no / 列表）。
    OptionValue,
    /// 复合命令的第二词子命令名（workspace/show/load/... 后）。
    Subcommand,
    /// 已加载插件名（plugin/load/unload 相关参数位置）。
    Plugin,
    /// 已加载插件的命令命名空间（namespace/load/unload 相关参数位置）。
    Namespace,
    /// 一整条命令：候选为全部顶层命令名（`alias`、`shell` 等接受命令的参数）。
    Command,
    /// 多行文本（表单字段）：带滚动条的多行输入框，Enter 换行，Ctrl+Enter 提交/下一步（#209）。
    Multiline,
    /// 当前活动 View 名（`ui view switch/remove`，#207）。
    ViewActive,
    /// 已移除 View 名（`ui view add`，#207；补全目标只有已移除的 View）。
    ViewRemoved,
    /// 插件自定义概念：core 内置类型表未覆盖，经 `complete_arg` 回调向归属插件取候选。
    Custom,
    /// 该位置没有可补全的来源：不弹出任何候选。
    NoCompletion,
}

/// 一个待提交命令的表单规格。
#[derive(Clone)]
pub(crate) struct FormSpec {
    /// 弹窗标题。
    pub(crate) title: String,
    /// 提交后执行的命令名。
    pub(crate) cmd: String,
    /// 命令行偏好下退回输入框的前缀。
    pub(crate) prefill: String,
    pub(crate) fields: Vec<FormField>,
}

#[derive(Clone)]
pub(crate) struct MenuItem {
    pub(crate) label: String,
    pub(crate) action: Action,
}

#[derive(Clone)]
pub(crate) struct MenuGroup {
    pub(crate) name: String,
    pub(crate) accel: char,
    pub(crate) items: Vec<MenuItem>,
}

/// 补全浮层最多同时可见的候选条数；超出部分靠窗口滚动跟随高亮。
pub(crate) const COMPLETION_VIEW: usize = 5;

/// 宿主内置菜单项：退出与信息弹窗命令由本地 `try_builtin` 分发，不进注册表；
/// 其余业务菜单全部由 cli-standard 插件经注册表登记（见 #90 / #150）。
fn builtin_groups() -> Vec<MenuGroup> {
    let t = crate::tr;
    vec![
        MenuGroup {
            name: t("menu.file").to_string(),
            accel: 'E',
            items: vec![MenuItem {
                label: t("menu.file.exit").to_string(),
                action: Action::Run(vec!["exit".to_string()]),
            }],
        },
        MenuGroup {
            name: t("menu.help").to_string(),
            accel: 'H',
            items: vec![
                MenuItem {
                    label: t("menu.help.about").to_string(),
                    action: Action::Run(vec!["about".to_string()]),
                },
                MenuItem {
                    label: t("menu.help.copyright").to_string(),
                    action: Action::Run(vec!["copyright".to_string()]),
                },
                MenuItem {
                    label: t("menu.help.license").to_string(),
                    action: Action::Run(vec!["license".to_string()]),
                },
                MenuItem {
                    label: t("menu.help.help").to_string(),
                    action: Action::Run(vec!["help".to_string()]),
                },
            ],
        },
    ]
}

/// 注册表字段类别序号 → 宿主补全类别。
fn reg_field_kind(kind: i32) -> FieldKind {
    use cli_core_types::ui::ui_field_kind as k;
    match kind {
        k::MEMBER => FieldKind::Member,
        k::REMOTE_PATH => FieldKind::RemotePath,
        k::LOCAL_PATH => FieldKind::LocalPath,
        k::OPTION_KEY => FieldKind::OptionKey,
        k::OPTION_VALUE => FieldKind::OptionValue,
        k::SUBCOMMAND => FieldKind::Subcommand,
        k::PLUGIN => FieldKind::Plugin,
        k::NAMESPACE => FieldKind::Namespace,
        k::NO_COMPLETION => FieldKind::NoCompletion,
        k::COMMAND => FieldKind::Command,
        k::MULTILINE => FieldKind::Multiline,
        k::VIEW_ACTIVE => FieldKind::ViewActive,
        k::VIEW_REMOVED => FieldKind::ViewRemoved,
        _ => FieldKind::Plain,
    }
}

/// 注册表表单规格 → 宿主表单规格。
fn reg_spec_to_spec(rs: ui_registry::RegFormSpec) -> FormSpec {
    FormSpec {
        title: rs.title,
        cmd: rs.cmd,
        prefill: rs.prefill,
        fields: rs
            .fields
            .into_iter()
            .map(|f| FormField {
                label: f.label,
                required: f.required,
                secret: f.secret,
                kind: reg_field_kind(f.kind),
                flag: f.flag,
                split: f.split,
            })
            .collect(),
    }
}

/// 按 argv 从注册表反查表单规格：先匹配复合命令（前两个 token，如 `workspace switch`），
/// 再匹配单 token 命令；未注册返回 `None`。
fn registry_form_spec(
    argv: &[String],
    form_fn: Option<&ui_registry::GetFormSpecFn>,
) -> Option<FormSpec> {
    // Try the longest command path first so nested three-word commands
    // (`ui component remove`) resolve before their parents (`ui component`).
    let max = argv.len().min(4);
    for n in (1..=max).rev() {
        let candidate = argv[..n].join(" ");
        if let Some(rs) = ui_registry::fetch_form_spec(&candidate, form_fn) {
            return Some(reg_spec_to_spec(rs));
        }
    }
    None
}

/// 注册表菜单动作 → 宿主动作；表单动作按需经查询钩子补全规格。
fn reg_action_to_action(
    action: ui_registry::RegMenuAction,
    form_fn: Option<&ui_registry::GetFormSpecFn>,
) -> Action {
    match action {
        ui_registry::RegMenuAction::Run(argv) => Action::Run(argv),
        ui_registry::RegMenuAction::FormCmd(cmd) => {
            match ui_registry::fetch_form_spec(&cmd, form_fn).map(reg_spec_to_spec) {
                // 规格缺失时降级为直接执行命令，避免菜单条目无响应。
                Some(spec) => Action::Form(Box::new(spec)),
                None => Action::Run(vec![cmd]),
            }
        }
    }
}

/// 注册表菜单组 → 宿主菜单组。
fn reg_groups_to_groups(
    groups: Vec<ui_registry::RegMenuGroup>,
    form_fn: Option<&ui_registry::GetFormSpecFn>,
) -> Vec<MenuGroup> {
    groups
        .into_iter()
        .map(|g| MenuGroup {
            name: g.name,
            accel: g.accel.chars().next().unwrap_or('\0'),
            items: g
                .items
                .into_iter()
                .map(|item| MenuItem {
                    label: item.label,
                    action: reg_action_to_action(item.action, form_fn),
                })
                .collect(),
        })
        .collect()
}

/// 解析当前生效菜单：插件经注册表登记的业务菜单，追加宿主内置的退出 / 信息弹窗组。
pub(crate) fn resolve_groups(
    menu_fn: Option<&ui_registry::GetMenuItemsFn>,
    form_fn: Option<&ui_registry::GetFormSpecFn>,
) -> Vec<MenuGroup> {
    let mut groups = reg_groups_to_groups(ui_registry::fetch_menu_items(menu_fn), form_fn);
    groups.extend(builtin_groups());
    groups.push(builtin_ui_group(form_fn));
    groups
}

/// 固定 `UI` 菜单（#207）：切换 / 移除 / 恢复 View。动作优先绑定注册表表单规格；
/// 规格缺失（无 cli-standard 的测试桩）时退化为直接执行对应命令行。
fn builtin_ui_group(form_fn: Option<&ui_registry::GetFormSpecFn>) -> MenuGroup {
    let t = crate::tr;
    let item = |label_key: &str, cmd: &str, argv: &[&str]| {
        let action = match ui_registry::fetch_form_spec(cmd, form_fn).map(reg_spec_to_spec) {
            Some(spec) => Action::Form(Box::new(spec)),
            None => Action::Run(argv.iter().map(|s| s.to_string()).collect()),
        };
        MenuItem { label: t(label_key).to_string(), action }
    };
    MenuGroup {
        name: t("menu.ui").to_string(),
        accel: 'U',
        items: vec![
            item("menu.ui.switch_view", "ui view switch", &["ui", "view", "switch"]),
            item("menu.ui.remove_view", "ui view remove", &["ui", "view", "remove"]),
            item("menu.ui.add_view", "ui view add", &["ui", "view", "add"]),
        ],
    }
}
