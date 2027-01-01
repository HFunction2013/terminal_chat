/// 激活中的弹窗。
pub(crate) enum Dialog {
    /// 命令参数表单：所有字段在同一个弹窗内展示，`focus` 指向当前字段。
    Form(FormDialog),
    /// 危险操作二次确认：确认后执行 `argv`，取消则丢弃。
    Confirm { message: String, argv: Vec<String> },
    /// 内置信息展示弹窗：标题 + 多行内容 + Close；内容按弹窗宽度平铺展示。
    Info { title: String, lines: Vec<String> },
}

/// 通用命令表单弹窗状态。
pub(crate) struct FormDialog {
    pub(crate) spec: FormSpec,
    pub(crate) values: Vec<String>,
    pub(crate) focus: usize,
}

pub(crate) struct App {
    /// 聊天记录。
    pub(crate) log: Vec<ChatLine>,
    /// 输入缓冲（作为 editline 的 `WriteableDocument`）。
    pub(crate) input: String,
    /// 命令历史。
    pub(crate) history: Vec<String>,
    /// 历史翻页位置：`None` 表示正在编辑新命令。
    pub(crate) history_idx: Option<usize>,
    /// 历史文件路径；`None` 表示不落盘（测试桩与未装配 wiring 的实例）。
    pub(crate) history_path: Option<PathBuf>,
    /// 是否跟随最新消息（`false` 表示用户向上回看，新消息不强制滚到底）。
    pub(crate) follow: bool,
    /// 聊天记录向上回看的行数（`0` 表示贴底）。
    pub(crate) scroll_y: usize,
    /// 当前输入前缀匹配出的补全候选。
    pub(crate) completions: Vec<String>,
    /// 候选循环下标。
    pub(crate) comp_idx: usize,
    /// 补全浮层窗口首项的全局下标（视口最多 `COMPLETION_VIEW` 条）。
    pub(crate) comp_scroll: usize,
    /// 候选浮层是否处于激活锁定态：激活后 Up/Down 在候选间移动，否则翻历史。
    pub(crate) completion_active: bool,
    /// 鼠标点选候选后，下一帧把焦点交回输入框（点击会先把焦点给到候选项）。
    pub(crate) refocus_input: bool,
    /// 激活中的配置弹窗；`None` 表示无弹窗。
    pub(crate) dialog: Option<Dialog>,
    /// 侧栏快照：当前会话 freq。
    pub(crate) current_freq: Option<String>,
    /// 侧栏快照：收集到的成员名。
    pub(crate) members: Vec<String>,
    /// 侧栏快照：当前 + 后台会话列表（来自 `sessions list` 输出）。
    pub(crate) sessions: Vec<SessionEntry>,
    /// 待拉取一次会话列表；空闲时投递 `sessions list`。
    pub(crate) pending_sessions: bool,
    /// 侧栏快照：已加载插件及其命令命名空间（来自 `plugin list` / `show plugins`）。
    pub(crate) plugins: Vec<PluginEntry>,
    /// 待拉取一次插件列表；空闲时投递 `plugin list`。
    pub(crate) pending_plugins: bool,
    /// 插件 / 命名空间装载或卸载后，待从 core 注册表重拉菜单组与侧栏栏目 / 条目模板。
    pub(crate) pending_ui: bool,
    /// 远端目录列举回调（cli-core `remote_list_dir`）；缺失时远端路径不补全。
    pub(crate) remote_list_dir: Option<ListRemoteDirFn>,
    /// 连接态查询回调（cli-core `is_connected`）；缺失时视为未连接。
    pub(crate) is_connected: Option<IsConnectedFn>,
    /// 设置命令中断标志的回调（cli-core `set_interrupted`）；缺失时 Ctrl+C 不中断。
    pub(crate) set_interrupted: Option<SetInterruptedFn>,
    /// 把当前频点写入 cli-core 状态槽的回调（cli-core `set_current_freq`）；
    /// 供插件底部状态栏回调读取；缺失时不写槽。
    pub(crate) set_current_freq: Option<SetCurrentFreqFn>,
    /// 注册表表单规格查询回调（cli-core `get_form_spec`）；命令行回车路径按
    /// 命令名反查已注册表单；缺失时不弹表单。
    pub(crate) get_form_spec: Option<ui_registry::GetFormSpecFn>,
    /// 已注册选项列举回调（cli-core `get_registered_options`）；缺失时选项 key 不补全。
    pub(crate) list_registered_options: Option<GetRegisteredOptionsFn>,
    /// 选项静态取值候选回调（cli-core `get_option_values`）；缺失时值位置不补全。
    pub(crate) get_option_values: Option<GetOptionValuesFn>,
    /// 已注册选项 key 缓存（供选项参数位置补全）。
    pub(crate) registered_options: Vec<String>,
    /// 顶层命令名列举回调（cli-core `list_commands`）；缺失时首词命令不补全。
    pub(crate) list_commands: Option<ListCommandsFn>,
    /// 当前顶层命令名缓存（供首词位置补全）。
    pub(crate) command_names: Vec<String>,
    /// 子命令列举回调（cli-core `list_subcommands`）；缺失时子命令位置不补全。
    pub(crate) list_subcommands: Option<ListSubcommandsFn>,
    /// 参数规格查询回调（cli-core `arg_spec`）；缺失时参数类别退化为不补全。
    pub(crate) arg_spec: Option<ArgSpecFn>,
    /// 自定义概念参数补全转发回调（cli-core `complete_arg`）；缺失时自定义类型不补全。
    pub(crate) complete_arg: Option<CompleteArgHostFn>,
    /// 已加载插件列举回调（cli-core `get_all_plugins`）；缺失时退回 `plugin list` 文本回填。
    pub(crate) get_all_plugins: Option<GetAllPluginsFn>,
    /// 命名空间挂载态查询回调（cli-core `is_namespace_active`）；缺失时快照视为未挂载。
    pub(crate) is_namespace_active: Option<IsNamespaceActiveFn>,
    /// 注册表底部状态栏片段（静态 label + 逐帧回调返回值）；宿主只拼接渲染。
    pub(crate) bottom_fragments: Vec<String>,
    /// 注册表侧栏栏目壳（插件登记）；空时不渲染任何栏目。
    pub(crate) side_sections: Vec<ui_registry::RegSideSection>,
    /// 注册表侧栏条目模板（前缀符号 + 内容占位）；实际条目名由宿主快照回填。
    pub(crate) side_items: Vec<ui_registry::RegSideItem>,
    /// 注册表栏目壳折叠态，按段 id 存取；缺省取段壳 `default_open`。
    pub(crate) side_open: HashMap<String, bool>,
    /// View 快照（`list_views`，含已移除）；固定侧栏 `View` 段与补全共用（#207）。
    pub(crate) views: Vec<ui_registry::RegView>,
    /// 当前 View 输出区组件文本行（`get_view_components`，#207）。
    pub(crate) view_components: Vec<String>,
    /// View 列表查询回调；刷新补全与每帧快照用（#207）。
    pub(crate) list_views: Option<ui_registry::ListViewsFn>,
    /// Static notification stack snapshot (core `get_notifications`, #206).
    pub(crate) notifications: Vec<crate::notifications::NotificationEntry>,
    /// Dynamic notification snapshot (core `get_dynamic_notifications`, #206).
    pub(crate) dynamic_notifications: Vec<crate::notifications::DynamicEntry>,
    /// Whether the right-side notification bar is open (toggled by status `N`).
    pub(crate) notification_open: bool,
    /// Spinner frame counter for dynamic notifications.
    pub(crate) notification_frame: usize,
    pub(crate) get_notifications: Option<GetNotificationsFn>,
    pub(crate) get_dynamic_notifications: Option<GetDynamicNotificationsFn>,
    pub(crate) remove_notification: Option<RemoveNotificationFn>,
    pub(crate) toggle_notification_expand: Option<ToggleNotificationExpandFn>,
    /// Global option reader, used for runtime UI visibility toggles (#174).
    pub(crate) get_option: Option<GetOptionFn>,
    /// Deferred command submitted by a double-clicked sidebar entry.
    pub(crate) pending_side_cmd: Option<Vec<String>>,
    /// 连接态快照（来自全局 / 会话选项）。
    pub(crate) username: String,
    pub(crate) server: String,
    /// 优先命令行：`PREFER_COMMAND_LINE` 为真值时，表单动作退回输入框预填。
    pub(crate) prefer_cli: bool,
    /// 裸输入当命令（`PREFER_NAKED_COMMANDS`）；关闭时裸输入是字面消息，`-` 开头才是命令。
    pub(crate) naked_commands: bool,
    /// 多行文本优先外部编辑器（`PREFER_EXTERNAL_EDITOR`）；关闭时走可滚动多行表单。
    pub(crate) external_editor: bool,
    /// 后台命令 worker；`None` 时退回同步执行（测试桩 / 回退路径）。
    pub(crate) worker: Option<CommandWorker>,
    /// 累积当前后台命令的实时输出文本，命令完成后供成员列表回填。
    pub(crate) worker_output: String,
    /// 当前/最近作业是否为回填型静默刷新（成员/会话/插件列表）：结果只更新侧栏快照，
    /// 不在输出区回显命令行、实时输出或结果消息。
    pub(crate) silent_refresh: bool,
    /// join/create（或重连）成功后待拉取一次当前成员 roster；空闲时投递 `active_users`。
    pub(crate) pending_roster: bool,
    /// 退出标志。
    pub(crate) exit: bool,
    /// 菜单栏 / 状态栏主题背景（对齐 upstream edit 配色）。
    pub(crate) menubar_bg: StraightRgba,
    /// 菜单栏 / 状态栏主题前景。
    pub(crate) menubar_fg: StraightRgba,
}

/// 当前补全上下文：类别、当前前缀、已提交命令路径与参数序号（1 起）。
struct CompletionCtx {
    kind: FieldKind,
    prefix: String,
    /// 已提交的命令路径词（不含正在输入的末词）。
    path: Vec<String>,
    /// 命令后参数序号（1 起）。
    arg_index: i32,
}

impl App {
    pub(crate) fn new() -> Self {
        let mut log = Vec::new();
        log.push(ChatLine { text: crate::tr("tui.hint").to_string(), kind: LineKind::System });
        Self {
            log,
            input: String::new(),
            history: Vec::new(),
            history_idx: None,
            history_path: None,
            follow: true,
            scroll_y: 0,
            completions: Vec::new(),
            comp_idx: 0,
            comp_scroll: 0,
            completion_active: false,
            refocus_input: false,
            dialog: None,
            get_option: None,
            pending_side_cmd: None,
            current_freq: None,
            members: Vec::new(),
            sessions: Vec::new(),
            pending_sessions: false,
            plugins: Vec::new(),
            pending_plugins: true,
            pending_ui: false,
            remote_list_dir: None,
            is_connected: None,
            set_interrupted: None,
            set_current_freq: None,
            get_form_spec: None,
            list_registered_options: None,
            get_option_values: None,
            registered_options: Vec::new(),
            list_commands: None,
            command_names: Vec::new(),
            list_subcommands: None,
            arg_spec: None,
            complete_arg: None,
            get_all_plugins: None,
            is_namespace_active: None,
            bottom_fragments: Vec::new(),
            side_sections: Vec::new(),
            side_items: Vec::new(),
            side_open: HashMap::new(),
            views: Vec::new(),
            view_components: Vec::new(),
            list_views: None,
            notifications: Vec::new(),
            dynamic_notifications: Vec::new(),
            notification_open: false,
            notification_frame: 0,
            get_notifications: None,
            get_dynamic_notifications: None,
            remove_notification: None,
            toggle_notification_expand: None,
            username: String::new(),
            server: String::new(),
            prefer_cli: false,
            naked_commands: false,
            external_editor: false,
            worker: None,
            worker_output: String::new(),
            silent_refresh: false,
            pending_roster: false,
            exit: false,
            menubar_bg: StraightRgba::zero(),
            menubar_fg: StraightRgba::zero(),
        }
    }

    pub(crate) fn push_line(&mut self, text: String, kind: LineKind) {
        for line in text.lines() {
            self.log.push(ChatLine { text: line.to_string(), kind });
        }
    }

    /// 回流一条后台命令实时输出：非静默作业回显到输出区；静默回填只累积到
    /// `worker_output` 供侧栏快照 reconcile，不进入输出区。
    pub(crate) fn drain_background(&mut self, text: &str, silent: bool) {
        if !silent {
            self.push_line(text.to_string(), LineKind::Result);
        }
        self.worker_output.push_str(text);
        self.worker_output.push('\n');
    }

    /// Ctrl+C：中断正在运行的后台命令，返回是否消费了该按键。
    ///
    /// 无命令运行时返回 `false`（不退出；退出仍走 Ctrl+Q）。中断标志由命令轮询
    /// 读取，worker 完成后结果照常回流，界面回到可输入态。
    pub(crate) fn interrupt_command(&mut self) -> bool {
        let running = self.worker.as_ref().map(|w| w.is_running()).unwrap_or(false);
        if !running {
            return false;
        }
        self.fire_interrupt();
        true
    }

    /// 置中断标志并在聊天记录提示中断（running 判断之外的副作用，便于测试）。
    fn fire_interrupt(&mut self) {
        if let Some(set_int) = self.set_interrupted {
            let _ = set_int(true);
        }
        self.push_line(crate::tr("tui.interrupt").to_string(), LineKind::System);
    }

    /// 从一条推送文本中收集成员名，并更新当前会话快照。
    pub(crate) fn note_push(&mut self, display: &str) {
        // display 形如 `!! [join:0.5] alice joined the freq`
        let kind = display.split('[').nth(1).and_then(|s| s.split(']').next()).unwrap_or("");
        let rest = display.split_once(']').map(|(_, r)| r.trim()).unwrap_or(display);
        let kind_name = kind.split(':').next().unwrap_or(kind);

        match kind_name {
            "join" => {
                if let Some(name) = rest.split_whitespace().next() {
                    self.add_member(name);
                }
            }
            "leave" => {
                if let Some(name) = rest.split_whitespace().next() {
                    self.members.retain(|m| m != name);
                }
            }
            "msg" => {
                if let Some(name) = rest.split(':').next() {
                    self.add_member(name.trim());
                }
            }
            _ => {}
        }
    }

    fn add_member(&mut self, name: &str) {
        if !name.is_empty() && !self.members.iter().any(|m| m == name) {
            self.members.push(name.to_string());
        }
    }

    /// 用 `freq_info` / `show active_users` 等命令的成员列表回填侧栏。
    ///
    /// 支持的行格式：
    /// - `freq_info`：`  - <nick> (<ip>)`、`Creator: <nick> (<ip>)`
    /// - `active_users`：`  <user> <nickname> [<flags>]`（取昵称列，昵称空时回退账号列）
    fn reconcile_members(&mut self, text: &str) {
        let mut names: Vec<String> = Vec::new();
        for line in text.lines() {
            let t = line.trim();
            if t.is_empty() {
                continue;
            }

            // freq_info 格式。
            if let Some(rest) = t.strip_prefix("- ").or_else(|| t.strip_prefix("Creator: ")) {
                let name = rest.split(" (").next().unwrap_or(rest).trim().to_string();
                push_unique(&mut names, &name);
                continue;
            }

            // active_users 格式；跳过汇总行（如 `3 user(s) in freq \`xxx\``）。
            if looks_like_summary_line(t) {
                continue;
            }
            let tokens: Vec<&str> = t.split_whitespace().collect();
            if let Some(name) = tokens.get(1).or(tokens.first()) {
                push_unique(&mut names, name);
            }
        }
        names.sort();
        names.dedup();
        if !names.is_empty() && names != self.members {
            self.members = names;
        }
    }

    /// 用 `sessions list` 输出回填侧栏会话列表快照。
    ///
    /// 支持行格式：
    /// - `  [0] session \`{freq}\` (current)`
    /// - `  [1] session \`{freq}\` (background)`
    /// - `  [0] main console (no freq session)`
    fn reconcile_sessions(&mut self, text: &str) {
        let mut entries: Vec<SessionEntry> = Vec::new();
        for line in text.lines() {
            let t = line.trim();
            if t.is_empty() {
                continue;
            }
            let current = t.contains("(current)");
            // 反引号内为 freq 名；main console 行无反引号，用固定名占位。
            let name = t
                .split('`')
                .nth(1)
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|| "main console".to_string());
            if name.is_empty() {
                continue;
            }
            entries.push(SessionEntry { name, current });
        }
        // 当前会话优先，组内按名排序；顺序抖动不触发整表替换重绘。
        entries.sort_by(|a, b| (!a.current, &a.name).cmp(&(!b.current, &b.name)));
        entries.dedup_by(|a, b| a.name == b.name);
        if !entries.is_empty() && entries != self.sessions {
            self.sessions = entries;
        }
    }

    /// 用 `plugin list` / `show plugins` 输出回填侧栏插件快照。
    ///
    /// 行格式：`  {plugin_name} (command: {command_namespace})`；空列表行跳过。
    fn reconcile_plugins(&mut self, text: &str) {
        let mut entries: Vec<PluginEntry> = Vec::new();
        for line in text.lines() {
            let t = line.trim();
            if t.is_empty() || t.contains("no plugins") {
                continue;
            }
            let Some((name, rest)) = t.split_once("(command:") else {
                continue;
            };
            let name = name.trim().to_string();
            let raw = rest.trim().trim_end_matches(')').trim().to_string();
            // 命名空间尾部 `*` 表示已挂载；剥离后单独记录挂载态。
            let active = raw.ends_with('*');
            let namespace = raw.trim_end_matches('*').trim().to_string();
            if name.is_empty() {
                continue;
            }
            entries.push(PluginEntry { name, namespace, active });
        }
        // 归一化排序 + 按名去重：注册表 / 输出顺序抖动不应触发整表替换重绘。
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries.dedup_by(|a, b| a.name == b.name);
        if !entries.is_empty() && entries != self.plugins {
            self.plugins = entries;
        }
    }

    /// 把 `(插件名, 命令命名空间, 是否挂载)` 三元组归一化为侧栏条目：按名排序去重。
    fn build_plugin_entries(rows: Vec<(String, String, bool)>) -> Vec<PluginEntry> {
        let mut entries: Vec<PluginEntry> = rows
            .into_iter()
            .map(|(name, namespace, active)| PluginEntry { name, namespace, active })
            .collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries.dedup_by(|a, b| a.name == b.name);
        entries
    }

    /// 直接读 core 已加载集合与挂载态重建侧栏插件快照。
    ///
    /// 摘除命名空间后，`plugin` 顶层命令已被移出路由表，后台 `plugin list` 不可路由、
    /// 解析不出条目，旧快照（含残留 `*`）会被"空列表不替换"守卫保留。这里绕过文本
    /// 命令，直接按 core 状态重建；符号缺失时由调用方退回文本回填路径。
    fn reconcile_plugins_from_core(&mut self) {
        let Some(fetch) = self.get_all_plugins else {
            return;
        };
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<PluginMetadata>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(Vec::new()));
        let _ = fetch(Out::from(&mut buf));
        let metas: Vec<PluginMetadata> = ManuallyDrop::into_inner(buf).into();
        let rows: Vec<(String, String, bool)> = metas
            .iter()
            .map(|m| {
                let active = match self.is_namespace_active {
                    Some(f) => {
                        let mut active: i32 = 0;
                        let _ = f(&m.name, Out::from(&mut active));
                        active == 1
                    }
                    None => false,
                };
                (m.name.to_string(), m.command_name.to_string(), active)
            })
            .collect();
        let entries = Self::build_plugin_entries(rows);
        if entries != self.plugins {
            self.plugins = entries;
        }
    }

    /// 由当前全局选项解析历史文件路径（PORTABLE + HISTORY_FILE，#198）。
    ///
    /// 每次使用时现算而不是只在启动时算一次，`setg HISTORY_FILE` /
    /// `setg PORTABLE` 才能不重启即生效。没有选项回调（测试桩）时返回 `None`。
    fn live_history_path(&self) -> Option<PathBuf> {
        let get = self.get_option?;
        let portable = crate::host_api::opt_get_effective(None, &get, "PORTABLE");
        let file = crate::host_api::opt_get_effective(None, &get, "HISTORY_FILE");
        Some(crate::history::path(crate::history::truthy(&portable), Some(file.as_str())))
    }

    /// 选项把历史路径改到了别处时，从新文件重载内存历史，让三端视图与磁盘一致。
    fn sync_history_path(&mut self) {
        let Some(path) = self.live_history_path() else { return };
        if self.history_path.as_deref() == Some(path.as_path()) {
            return;
        }
        self.history = crate::history::load(&path);
        self.history_idx = None;
        self.history_path = Some(path);
    }

    /// 历史上翻：取更早一条命令。
    pub(crate) fn history_prev(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let idx = match self.history_idx {
            Some(i) => i.saturating_sub(1),
            None => self.history.len() - 1,
        };
        self.history_idx = Some(idx);
        self.input = self.history[idx].clone();
    }

    /// 历史下翻：取更晚一条，回到末尾时清空输入框。
    pub(crate) fn history_next(&mut self) {
        match self.history_idx {
            Some(i) if i + 1 < self.history.len() => {
                let idx = i + 1;
                self.history_idx = Some(idx);
                self.input = self.history[idx].clone();
            }
            _ => {
                self.history_idx = None;
                self.input.clear();
            }
        }
    }

    /// 向上回看一页：脱离跟随，滚动偏移增加一页。
    pub(crate) fn scroll_up(&mut self, page: usize) {
        self.follow = false;
        self.scroll_y = self.scroll_y.saturating_add(page.max(1));
    }

    /// 向下翻一页；回到底部时恢复跟随最新消息。
    pub(crate) fn scroll_down(&mut self, page: usize) {
        let page = page.max(1);
        if self.scroll_y <= page {
            self.scroll_y = 0;
            self.follow = true;
        } else {
            self.scroll_y -= page;
        }
    }

    /// Read one effective option via host callback, falling back to the cached
    /// connection snapshot when the callback is unavailable (tests/stubs).
    fn dialog_option(&self, key: &str) -> String {
        let Some(get) = self.get_option else { return String::new() };
        crate::host_api::opt_get_effective(None, &get, key)
    }

    /// Values prefilled into the unified connect form.
    fn connect_form_values(&self, server_override: Option<String>) -> Vec<String> {
        let mut server = server_override.unwrap_or_else(|| {
            let stored = self.dialog_option("SERVER");
            if stored.is_empty() { self.server.clone() } else { stored }
        });
        let port = self.dialog_option("PORT");
        if !server.is_empty() && !server.contains(':') && !port.is_empty() {
            server = format!("{server}:{port}");
        }
        let username = {
            let stored = self.dialog_option("USERNAME");
            if stored.is_empty() { self.username.clone() } else { stored }
        };
        let verify = self.dialog_option("VERIFY_SERVER_CERTIFICATE");
        let verify = if verify.trim().is_empty() { "off".to_string() } else { verify };
        let ca = self.dialog_option("SERVER_CA_CERTIFICATE");
        let password = self.dialog_option("SERVER_PASSWORD");
        vec![server, username, verify, ca, password]
    }

    /// Build the unified connect form spec (server, username, certificate
    /// verification, CA certificate) shared by menu and typed dialogs.
    pub(crate) fn connect_form_spec() -> FormSpec {
        FormSpec {
            title: crate::tr("dialog.connect").to_string(),
            cmd: "connect".to_string(),
            prefill: "connect ".to_string(),
            fields: vec![
                FormField {
                    label: crate::tr("dialog.connect_server").to_string(),
                    required: true,
                    secret: false,
                    kind: FieldKind::Plain,
                    flag: String::new(),
                    split: false,
                },
                FormField {
                    label: crate::tr("dialog.nickname").to_string(),
                    required: false,
                    secret: false,
                    kind: FieldKind::Plain,
                    flag: String::new(),
                    split: false,
                },
                FormField {
                    label: crate::tr("dialog.connect_verify").to_string(),
                    required: false,
                    secret: false,
                    kind: FieldKind::Plain,
                    flag: String::new(),
                    split: false,
                },
                FormField {
                    label: crate::tr("dialog.connect_ca_certificate").to_string(),
                    required: false,
                    secret: false,
                    kind: FieldKind::LocalPath,
                    flag: String::new(),
                    split: false,
                },
                FormField {
                    label: crate::tr("dialog.connect_password").to_string(),
                    required: false,
                    secret: true,
                    kind: FieldKind::Plain,
                    flag: String::new(),
                    split: false,
                },
            ],
        }
    }

    fn show_form(&mut self, spec: &FormSpec, values: Vec<String>) {
        let focus = if spec.cmd == "connect" {
            values
                .iter()
                .position(|v| v.trim().is_empty())
                .unwrap_or(0)
        } else {
            0
        };
        self.dialog = Some(Dialog::Form(FormDialog {
            spec: spec.clone(),
            values,
            focus: focus.min(spec.fields.len().saturating_sub(1)),
        }));
        self.refocus_input = true;
    }

    /// Open the unified connect form prefilled from current settings. A
    /// server override (e.g. `/connect host`) wins over the stored SERVER.
    pub(crate) fn open_connect_dialog(&mut self, server_override: Option<String>) {
        let spec = Self::connect_form_spec();
        let values = self.connect_form_values(server_override);
        self.show_form(&spec, values);
    }

    /// Open a command form. All fields are rendered together in one modal.
    pub(crate) fn open_form(&mut self, spec: &FormSpec) {
        let values = if spec.cmd == "connect" {
            self.connect_form_values(None)
        } else {
            vec![String::new(); spec.fields.len()]
        };
        self.show_form(spec, values);
    }

    /// 打开危险操作二次确认弹窗。
    pub(crate) fn open_confirm(&mut self, message: String, argv: Vec<String>) {
        self.dialog = Some(Dialog::Confirm { message, argv });
    }

    /// 打开内置信息展示弹窗（帮助 / 关于 / 版权 / 许可）。
    pub(crate) fn open_info(&mut self, title: String, lines: Vec<String>) {
        self.dialog = Some(Dialog::Info { title, lines });
    }

    /// 展示内置信息：命令行偏好开启时直接落到终端输出区，否则弹 Info 窗。
    fn present_info(&mut self, title: String, lines: Vec<String>) {
        if self.prefer_cli {
            self.push_line(title, LineKind::Result);
            for line in lines {
                self.push_line(line, LineKind::Result);
            }
        } else {
            self.open_info(title, lines);
        }
    }

    /// 返回弹窗当前阶段正在编辑的文本缓冲。
    pub(crate) fn dialog_buffer(&mut self) -> Option<&mut String> {
        let d = self.dialog.as_mut()?;
        match d {
            Dialog::Form(form) => Some(&mut form.values[form.focus]),
            Dialog::Confirm { .. } | Dialog::Info { .. } => None,
        }
    }

    /// 回到最新消息并恢复跟随。
    pub(crate) fn follow_latest(&mut self) {
        self.follow = true;
        self.scroll_y = 0;
    }

    /// 返回当前正在编辑的缓冲：有弹窗时为弹窗字段，否则为主输入框。
    fn active_buffer(&mut self) -> Option<&mut String> {
        if self.dialog.is_some() { self.dialog_buffer() } else { Some(&mut self.input) }
    }

    /// 经 core 列举某父命令的直接子命令名；回调缺失返回空。
    fn fetch_subcommands(&self, parent: &str) -> Vec<String> {
        let Some(list) = self.list_subcommands else { return Vec::new() };
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        let _ = unsafe { list(&parent.into(), Out::from(&mut buf)) };
        ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect()
    }

    /// 查询命令路径在某参数位置的规格：返回 (内置类别序号, 自定义类型名)。
    fn fetch_arg_spec(&self, path: &str, arg_index: i32) -> (i32, String) {
        use cli_core_types::ui::ui_field_kind as k;
        let Some(query) = self.arg_spec else { return (k::PLAIN, String::new()) };
        let mut spec: ManuallyDrop<safer_ffi::String> =
            ManuallyDrop::new(safer_ffi::String::from(String::new()));
        let _ = unsafe { query(&path.into(), &arg_index, Out::from(&mut spec)) };
        let row = ManuallyDrop::into_inner(spec).to_string();
        match row.split_once('|') {
            Some((kind, custom)) => (kind.trim().parse().unwrap_or(k::PLAIN), custom.to_string()),
            // core 未命中命令 / 参数位置：不补全。
            None => (k::NO_COMPLETION, String::new()),
        }
    }

    /// 判定当前活动缓冲的补全上下文（表单字段类别 / 命令路径与参数序号）。
    fn completion_context(&self) -> CompletionCtx {
        if let Some(Dialog::Form(form)) = &self.dialog {
            return CompletionCtx {
                kind: form.spec.fields[form.focus].kind,
                prefix: form.values[form.focus].clone(),
                path: Vec::new(),
                arg_index: 0,
            };
        }
        let raw = self.input.trim_start();
        let body = raw.strip_prefix('/').unwrap_or(raw);
        let trailing = body.ends_with(' ');
        let parts: Vec<&str> = body.split_whitespace().collect();
        if parts.is_empty() {
            return CompletionCtx {
                kind: FieldKind::Plain,
                prefix: String::new(),
                path: Vec::new(),
                arg_index: 0,
            };
        }
        let committed: Vec<String>;
        let prefix: String;
        if trailing {
            committed = parts.iter().map(|s| s.to_string()).collect();
            prefix = String::new();
        } else {
            committed = parts[..parts.len() - 1].iter().map(|s| s.to_string()).collect();
            prefix = parts[parts.len() - 1].to_string();
        }
        if committed.is_empty() {
            // 首词位置：命令名补全。
            return CompletionCtx {
                kind: FieldKind::Plain,
                prefix,
                path: Vec::new(),
                arg_index: 0,
            };
        }
        let cmd = committed[0].clone();
        let arg_index = committed.len() as i32;
        // Any committed path with registered subcommands completes the next
        // subcommand name (`ui view`, `ui component`, ...).
        let committed_path = committed.join(" ");
        if !self.fetch_subcommands(&committed_path).is_empty() {
            return CompletionCtx {
                kind: FieldKind::Subcommand,
                prefix,
                path: committed,
                arg_index,
            };
        }
        // `set`/`setg` 的值位置：第二个已提交词是已注册选项 key，当前词为其值。
        if matches!(cmd.as_str(), "set" | "setg") && committed.len() == 2 {
            let key = committed[1].to_uppercase();
            if self.registered_options.iter().any(|k| k.to_uppercase() == key) {
                return CompletionCtx {
                    kind: FieldKind::OptionValue,
                    prefix,
                    path: committed,
                    arg_index: 2,
                };
            }
        }
        let path = committed.join(" ");
        let (kind_no, custom) = self.fetch_arg_spec(&path, arg_index);
        let kind = if !custom.is_empty() { FieldKind::Custom } else { reg_field_kind(kind_no) };
        CompletionCtx { kind, prefix, path: committed, arg_index }
    }

    /// 自定义概念参数候选：经 core `complete_arg` 转发到归属插件回调。
    fn custom_candidates(&self, ctx: &CompletionCtx) -> Vec<String> {
        let Some(complete) = self.complete_arg else { return Vec::new() };
        let argv: Vec<safer_ffi::String> = ctx
            .path
            .iter()
            .cloned()
            .chain(std::iter::once(ctx.prefix.clone()))
            .map(|s| s.into())
            .collect();
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        let _ = unsafe {
            complete(
                &safer_ffi::vec::Vec::from(argv),
                &ctx.arg_index,
                &ctx.prefix.clone().into(),
                Out::from(&mut buf),
            )
        };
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
        values.into_iter().filter(|v| v.starts_with(prefix)).collect()
    }

    /// 依据当前类别刷新补全候选：命令名 / 子命令 / 成员名 / 路径 / 选项 key / 自定义概念。
    pub(crate) fn refresh_completions(&mut self) {
        // 空提示符不产生候选：`starts_with("")` 会命中全部命令，让浮层常驻并
        // 盖住聊天区；同时空输入下 `Up/Down` 也没有可翻的候选。
        if self.dialog.is_none() && self.input.trim().is_empty() {
            if !self.completions.is_empty() {
                self.completions.clear();
                self.comp_idx = 0;
                self.comp_scroll = 0;
                self.completion_active = false;
            }
            return;
        }
        self.refresh_command_names();
        let ctx = self.completion_context();
        let cands: Vec<String> = match ctx.kind {
            FieldKind::Plain => {
                // 表单内自由文本不补全；主命令行首词匹配命令名。
                if self.dialog.is_some() {
                    Vec::new()
                } else {
                    self.command_names
                        .iter()
                        .filter(|c| c.starts_with(&ctx.prefix))
                        .cloned()
                        .collect()
                }
            }
            FieldKind::Subcommand => self
                .fetch_subcommands(&ctx.path.join(" "))
                .iter()
                .filter(|s| s.starts_with(&ctx.prefix))
                .cloned()
                .collect(),
            FieldKind::Member => self
                .members
                .iter()
                .filter(|m| member_completion_candidate(m, &ctx.prefix, &self.username))
                .cloned()
                .collect(),
            FieldKind::Plugin => self
                .plugins
                .iter()
                .filter(|p| p.name.starts_with(&ctx.prefix))
                .map(|p| p.name.clone())
                .collect(),
            FieldKind::Namespace => self
                .plugins
                .iter()
                .filter(|p| p.namespace.starts_with(&ctx.prefix))
                .map(|p| p.namespace.clone())
                .collect(),
            FieldKind::RemotePath => {
                let (parent, base) = split_path_prefix(&ctx.prefix);
                self.remote_candidates(parent, base)
            }
            FieldKind::LocalPath => {
                let (parent, base) = split_path_prefix(&ctx.prefix);
                local_candidates(parent, base)
            }
            FieldKind::OptionKey => {
                let needle = ctx.prefix.to_uppercase();
                self.registered_options
                    .iter()
                    .filter(|k| k.to_uppercase().starts_with(&needle))
                    .cloned()
                    .collect()
            }
            FieldKind::OptionValue => self.option_value_candidates(&ctx.path[1], &ctx.prefix),
            FieldKind::Command => {
                self.command_names.iter().filter(|c| c.starts_with(&ctx.prefix)).cloned().collect()
            }
            FieldKind::ViewActive | FieldKind::ViewRemoved => {
                let want_removed = ctx.kind == FieldKind::ViewRemoved;
                self.views
                    .iter()
                    .filter(|v| v.removed == want_removed && v.name.starts_with(&ctx.prefix))
                    .map(|v| v.name.clone())
                    .collect()
            }
            FieldKind::Custom => self.custom_candidates(&ctx),
            FieldKind::Multiline | FieldKind::NoCompletion => Vec::new(),
        };
        // 仅当候选集合实际变化时才回到首项并退出选择态；重绘帧保留当前
        // 高亮与视口位置，否则方向键移动高亮后下一帧会被刷回顶部。
        let changed = self.completions != cands;
        self.completions = cands;
        if changed {
            self.comp_idx = 0;
            self.comp_scroll = 0;
            self.completion_active = false;
        } else if self.comp_idx >= self.completions.len() {
            self.comp_idx = 0;
        }
    }

    /// 经插件回调列举远端目录条目，按基名前缀过滤并补回父目录前缀。
    fn remote_candidates(&self, parent: &str, base: &str) -> Vec<String> {
        let Some(list_dir) = self.remote_list_dir else {
            return Vec::new();
        };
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

    /// 从宿主注册表刷新已注册选项 key 缓存（供选项参数位置补全）。
    pub(crate) fn refresh_registered_options(&mut self) {
        let Some(list) = self.list_registered_options else {
            self.registered_options = Vec::new();
            return;
        };
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        let _ = unsafe { list(Out::from(&mut buf)) };
        self.registered_options =
            ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect();
    }

    /// 从 core 命令表刷新顶层命令名缓存（供首词位置补全）。
    pub(crate) fn refresh_command_names(&mut self) {
        let Some(list) = self.list_commands else {
            self.command_names = Vec::new();
            return;
        };
        let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
            ManuallyDrop::new(safer_ffi::vec::Vec::from(std::vec::Vec::new()));
        let _ = unsafe { list(Out::from(&mut buf)) };
        self.command_names = ManuallyDrop::into_inner(buf).iter().map(|s| s.to_string()).collect();
    }

    /// 接受当前高亮候选：替换活动缓冲的末词（路径候选已含父目录前缀）。
    /// 侧栏条目双击（或 Enter）：把名称追加到主输入框末尾，空格分隔；
    /// 不替换正在输入的末词。弹窗表单打开时不向主输入框写入。
    #[cfg(test)]
    fn append_entry_to_input(&mut self, name: &str) {
        if self.dialog.is_some() || name.is_empty() {
            return;
        }
        if !self.input.is_empty() && !self.input.ends_with(' ') {
            self.input.push(' ');
        }
        self.input.push_str(name);
        self.refocus_input = true;
    }

    /// 主命令行下非目录候选接受后补一个空格，进入下一参数位置并刷新该位置补全；
    /// 表单字段为单值，不追加分隔空格。
    pub(crate) fn accept_completion(&mut self) {
        let Some(cand) = self.completions.get(self.comp_idx).cloned() else {
            return;
        };
        let in_dialog = self.dialog.is_some();
        let Some(buf) = self.active_buffer() else {
            return;
        };
        let leading_slash = !in_dialog && buf.trim_start().starts_with('/');
        let trimmed = buf.trim_end().to_string();
        let body = if leading_slash {
            trimmed.trim_start().strip_prefix('/').unwrap_or("")
        } else {
            trimmed.as_str()
        };
        let mut parts: Vec<&str> = body.split_whitespace().collect();
        if body.is_empty() {
            *buf = format!("{}{}", if leading_slash { "/" } else { "" }, cand);
        } else {
            // 末尾为空格时末词为空（已被 split 丢弃），parts 全是已确认前缀，直接追加；
            // 否则替换正在输入的末词。
            if !buf.ends_with(' ') {
                parts.pop();
            }
            parts.push(cand.as_str());
            let prefix = if leading_slash { "/" } else { "" };
            *buf = format!("{prefix}{}", parts.join(" "));
        }
        if !in_dialog && !cand.ends_with('/') {
            buf.push(' ');
        }
        self.completion_active = false;
        self.refresh_completions();
        // 接受后下一帧把焦点交回当前输入框（主命令行或弹窗当前字段）；
        // 鼠标点选候选会先把焦点给到候选项，需在下一帧夺回。主框 / 弹窗
        // 渲染段各自在自己的输入框上下文里消费该标志。
        self.refocus_input = true;
    }

    /// 在候选列表中循环切换高亮下标。列表尚未激活时首下选首项、首上选末项，
    /// 之后按方向循环；激活状态由本函数统一维护，调用方无需预先设置。
    pub(crate) fn cycle_completion(&mut self, delta: isize) {
        let n = self.completions.len();
        if n == 0 {
            return;
        }
        if !self.completion_active {
            self.completion_active = true;
            self.comp_idx = if delta > 0 { 0 } else { n - 1 };
        } else {
            self.comp_idx =
                if delta > 0 { (self.comp_idx + 1) % n } else { (self.comp_idx + n - 1) % n };
        }
        self.clamp_completion_scroll();
    }

    /// 把补全浮层窗口对齐到高亮项：高亮不在视口内时平移窗口，并钳制到
    /// 最后一个可见窗口。视口最多 [`COMPLETION_VIEW`] 条。
    pub(crate) fn clamp_completion_scroll(&mut self) {
        let n = self.completions.len();
        if n == 0 {
            self.comp_scroll = 0;
            return;
        }
        let view = COMPLETION_VIEW.min(n);
        let last = n.saturating_sub(view);
        if self.comp_idx < self.comp_scroll {
            self.comp_scroll = self.comp_idx;
        } else if self.comp_idx >= self.comp_scroll + view {
            self.comp_scroll = self.comp_idx - view + 1;
        }
        self.comp_scroll = self.comp_scroll.min(last);
    }

    /// 当前是否已建立服务器连接；回调缺失或回报 0 时视为未连接。
    pub(crate) fn connected(&self) -> bool {
        let Some(f) = self.is_connected else {
            return false;
        };
        let mut buf: ManuallyDrop<i32> = ManuallyDrop::new(0);
        let _res = f(Out::from(&mut buf));
        ManuallyDrop::into_inner(buf) != 0
    }

    /// 命令成功后把频点快照切到目标值（或清空）。
    fn note_freq_success(&mut self, argv: &[String]) {
        let cmd = argv.first().map(|s| s.as_str()).unwrap_or("");
        match cmd {
            "join_freq" | "create_freq" => {
                if let Some(f) = argv.get(1) {
                    self.current_freq = Some(f.clone());
                }
            }
            "leave_freq" | "disband" | "background" => self.current_freq = None,
            // `sessions interact <freq>` 切换到后台频点；回填目标频点快照。
            "sessions" => {
                if argv.get(1).map(|s| s.as_str()) == Some("interact") {
                    if let Some(f) = argv.get(2) {
                        self.current_freq = Some(f.clone());
                    }
                }
            }
            _ => {}
        }
    }
}
