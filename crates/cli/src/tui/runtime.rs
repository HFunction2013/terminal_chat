/// 运行 TUI 主循环（edit retained-mode 骨架）。
/// cli-core symbols shared by every front-end (TUI and GUI).
///
/// Both front-ends drive the same [`App`] state machine, so the symbol table is
/// resolved once here instead of being duplicated per entry point.
#[derive(Clone, Copy)]
pub(crate) struct Wiring {
    pub(crate) run_command: RunCommandFn,
    pub(crate) take_pushes: PushDrainFn,
    pub(crate) get_option: GetOptionFn,
    pub(crate) get_session: Option<GetOptionFn>,
    pub(crate) set_tui_mode: SetTuiModeFn,
    /// 可选：旧 core 没有 GUI 标记符号时退化为仅 TUI 模式。
    #[cfg_attr(not(feature = "enable-gui"), allow(dead_code))]
    pub(crate) set_gui_mode: Option<SetGuiModeFn>,
    pub(crate) output_drain: OutputDrainFn,
    pub(crate) remote_list_dir: Option<ListRemoteDirFn>,
    pub(crate) is_connected: Option<IsConnectedFn>,
    pub(crate) registered_options: Option<GetRegisteredOptionsFn>,
    pub(crate) option_values: Option<GetOptionValuesFn>,
    pub(crate) list_commands: Option<ListCommandsFn>,
    pub(crate) list_subcommands: Option<ListSubcommandsFn>,
    pub(crate) arg_spec: Option<ArgSpecFn>,
    pub(crate) complete_arg: Option<CompleteArgHostFn>,
    pub(crate) set_interrupted: Option<SetInterruptedFn>,
    pub(crate) set_current_freq: Option<SetCurrentFreqFn>,
    pub(crate) terminal_busy: Option<TerminalBusyFn>,
    pub(crate) get_menu_items: Option<ui_registry::GetMenuItemsFn>,
    pub(crate) get_form_spec: Option<ui_registry::GetFormSpecFn>,
    pub(crate) get_bottom_fragments: Option<ui_registry::GetBottomFragmentsFn>,
    pub(crate) get_side_sections: Option<ui_registry::GetSideSectionsFn>,
    pub(crate) get_side_items: Option<ui_registry::GetSideItemsFn>,
    pub(crate) list_views: Option<ui_registry::ListViewsFn>,
    pub(crate) get_view_components: Option<ui_registry::GetViewComponentsFn>,
    pub(crate) get_notifications: Option<GetNotificationsFn>,
    pub(crate) get_dynamic_notifications: Option<GetDynamicNotificationsFn>,
    pub(crate) remove_notification: Option<RemoveNotificationFn>,
    pub(crate) toggle_notification_expand: Option<ToggleNotificationExpandFn>,
    pub(crate) get_all_plugins: Option<GetAllPluginsFn>,
    pub(crate) is_namespace_active: Option<IsNamespaceActiveFn>,
}

impl Wiring {
    /// Resolve the shared symbol table; only the mandatory symbols can fail.
    pub(crate) fn load(lib: &'static libloading::Library) -> std::result::Result<Self, String> {
        unsafe {
            let required = |name: &str| format!("Failed to find symbol '{name}'");
            Ok(Self {
                run_command: *lib
                    .get::<RunCommandFn>(b"run_command\0")
                    .map_err(|e| format!("{}: {e}", required("run_command")))?,
                take_pushes: *lib
                    .get::<PushDrainFn>(b"tc_cli_push_drain\0")
                    .map_err(|e| format!("{}: {e}", required("tc_cli_push_drain")))?,
                get_option: *lib
                    .get::<GetOptionFn>(b"get_global_option\0")
                    .map_err(|e| format!("{}: {e}", required("get_global_option")))?,
                get_session: lib.get::<GetOptionFn>(b"get_session_option\0").ok().map(|s| *s),
                set_tui_mode: *lib
                    .get::<SetTuiModeFn>(b"tc_cli_set_tui_mode\0")
                    .map_err(|e| format!("{}: {e}", required("tc_cli_set_tui_mode")))?,
                set_gui_mode: lib.get::<SetGuiModeFn>(b"tc_cli_set_gui_mode\0").ok().map(|s| *s),
                output_drain: *lib
                    .get::<OutputDrainFn>(b"tc_cli_output_drain\0")
                    .map_err(|e| format!("{}: {e}", required("tc_cli_output_drain")))?,
                // Optional symbols: a missing one only degrades one completion
                // source or one status fragment, it never blocks start-up.
                remote_list_dir: lib.get::<ListRemoteDirFn>(b"remote_list_dir\0").ok().map(|s| *s),
                is_connected: lib.get::<IsConnectedFn>(b"is_connected\0").ok().map(|s| *s),
                registered_options: lib
                    .get::<GetRegisteredOptionsFn>(b"get_registered_options\0")
                    .ok()
                    .map(|s| *s),
                option_values: lib
                    .get::<GetOptionValuesFn>(b"get_option_values\0")
                    .ok()
                    .map(|s| *s),
                list_commands: lib.get::<ListCommandsFn>(b"list_commands\0").ok().map(|s| *s),
                list_subcommands: lib
                    .get::<ListSubcommandsFn>(b"list_subcommands\0")
                    .ok()
                    .map(|s| *s),
                arg_spec: lib.get::<ArgSpecFn>(b"arg_spec\0").ok().map(|s| *s),
                complete_arg: lib.get::<CompleteArgHostFn>(b"complete_arg\0").ok().map(|s| *s),
                set_interrupted: lib.get::<SetInterruptedFn>(b"set_interrupted\0").ok().map(|s| *s),
                set_current_freq: lib
                    .get::<SetCurrentFreqFn>(b"set_current_freq\0")
                    .ok()
                    .map(|s| *s),
                terminal_busy: lib
                    .get::<TerminalBusyFn>(b"tc_cli_terminal_is_busy\0")
                    .ok()
                    .map(|s| *s),
                get_menu_items: lib
                    .get::<ui_registry::GetMenuItemsFn>(b"get_menu_items\0")
                    .ok()
                    .map(|s| *s),
                get_form_spec: lib
                    .get::<ui_registry::GetFormSpecFn>(b"get_form_spec\0")
                    .ok()
                    .map(|s| *s),
                get_bottom_fragments: lib
                    .get::<ui_registry::GetBottomFragmentsFn>(b"get_bottom_fragments\0")
                    .ok()
                    .map(|s| *s),
                get_side_sections: lib
                    .get::<ui_registry::GetSideSectionsFn>(b"get_side_sections\0")
                    .ok()
                    .map(|s| *s),
                get_side_items: lib
                    .get::<ui_registry::GetSideItemsFn>(b"get_side_items\0")
                    .ok()
                    .map(|s| *s),
                list_views: lib.get::<ui_registry::ListViewsFn>(b"list_views\0").ok().map(|s| *s),
                get_view_components: lib
                    .get::<ui_registry::GetViewComponentsFn>(b"get_view_components\0")
                    .ok()
                    .map(|s| *s),
                get_notifications: lib
                    .get::<GetNotificationsFn>(b"get_notifications\0")
                    .ok()
                    .map(|s| *s),
                get_dynamic_notifications: lib
                    .get::<GetDynamicNotificationsFn>(b"get_dynamic_notifications\0")
                    .ok()
                    .map(|s| *s),
                remove_notification: lib
                    .get::<RemoveNotificationFn>(b"remove_notification\0")
                    .ok()
                    .map(|s| *s),
                toggle_notification_expand: lib
                    .get::<ToggleNotificationExpandFn>(b"toggle_notification_expand\0")
                    .ok()
                    .map(|s| *s),
                get_all_plugins: lib.get::<GetAllPluginsFn>(b"get_all_plugins\0").ok().map(|s| *s),
                is_namespace_active: lib
                    .get::<IsNamespaceActiveFn>(b"is_namespace_active\0")
                    .ok()
                    .map(|s| *s),
            })
        }
    }

    /// Build an [`App`] pre-wired with this symbol table and a command worker.
    pub(crate) fn into_app(self) -> App {
        let mut app = App::new();
        app.remote_list_dir = self.remote_list_dir;
        app.is_connected = self.is_connected;
        // 历史文件：PORTABLE 决定目录归属（便携配置整体随工作目录走），
        // HISTORY_FILE 可显式指定路径（#198）；三种前端共用同一个 `.tcclihistory`（#192）。
        let portable = crate::host_api::opt_get_effective(None, &self.get_option, "PORTABLE");
        let file = crate::host_api::opt_get_effective(None, &self.get_option, "HISTORY_FILE");
        let history_path =
            crate::history::path(crate::history::truthy(&portable), Some(file.as_str()));
        app.history = crate::history::load(&history_path);
        app.history_path = Some(history_path);
        app.set_interrupted = self.set_interrupted;
        app.set_current_freq = self.set_current_freq;
        app.get_option = Some(self.get_option);
        app.get_form_spec = self.get_form_spec;
        app.list_views = self.list_views;
        app.get_notifications = self.get_notifications;
        app.get_dynamic_notifications = self.get_dynamic_notifications;
        app.remove_notification = self.remove_notification;
        app.toggle_notification_expand = self.toggle_notification_expand;
        app.notifications =
            crate::notifications::fetch_notifications(self.get_notifications.as_ref());
        app.dynamic_notifications = crate::notifications::fetch_dynamic_notifications(
            self.get_dynamic_notifications.as_ref(),
        );
        app.views = ui_registry::fetch_views(self.list_views.as_ref());
        app.view_components = ui_registry::fetch_view_components(self.get_view_components.as_ref());
        app.list_registered_options = self.registered_options;
        app.get_option_values = self.option_values;
        app.list_commands = self.list_commands;
        app.list_subcommands = self.list_subcommands;
        app.arg_spec = self.arg_spec;
        app.complete_arg = self.complete_arg;
        app.get_all_plugins = self.get_all_plugins;
        app.is_namespace_active = self.is_namespace_active;
        app.bottom_fragments =
            ui_registry::fetch_bottom_fragments(self.get_bottom_fragments.as_ref())
                .into_iter()
                .map(|f| f.label)
                .collect();
        app.side_sections = ui_registry::fetch_side_sections(self.get_side_sections.as_ref());
        app.side_items = ui_registry::fetch_side_items(self.get_side_items.as_ref());
        for section in &app.side_sections {
            app.side_open.entry(section.id.clone()).or_insert(section.default_open);
        }
        app.attach_worker(self.run_command);
        app
    }
}

pub fn run(wiring: &Wiring, auto_connect: bool) -> Result<()> {
    use std::io::IsTerminal;
    if !std::io::stdout().is_terminal() {
        anyhow::bail!("--tui requires an interactive terminal (stdout is not a tty)");
    }

    // 进入 TUI 模式：命令输出改走内存缓冲，不再直写终端。
    unsafe { (wiring.set_tui_mode)(true) };

    let _sys_deinit = sys::init()?;
    arena::init(SCRATCH_ARENA_CAPACITY)?;

    let mut vt_parser = vt::Parser::new();
    let mut input_parser = input::Parser::new();
    let mut tui = Tui::new()?;

    let initial_size = sys::switch_modes()?;
    tui.set_size(initial_size);

    // 主题配色，对齐 upstream microsoft/edit：菜单栏背景由背景色与亮蓝按 1/2
    // 混合，前景取对比色；浮层 / 弹窗由背景 2/3 与前景 1/3 混合。
    let menubar_bg = tui.indexed(IndexedColor::Background).oklab_blend(tui.indexed_alpha(
        IndexedColor::BrightBlue,
        1,
        2,
    ));
    let menubar_fg = tui.contrasted(menubar_bg);
    let floater_bg = tui
        .indexed_alpha(IndexedColor::Background, 2, 3)
        .oklab_blend(tui.indexed_alpha(IndexedColor::Foreground, 1, 3));
    let floater_fg = tui.contrasted(floater_bg);
    tui.set_floater_default_bg(floater_bg);
    tui.set_floater_default_fg(floater_fg);
    tui.set_modal_default_bg(floater_bg);
    tui.set_modal_default_fg(floater_fg);

    // 进 alternate screen、鼠标跟踪、括号粘贴（跳过 OSC 颜色探测，用默认主题）。
    sys::write_stdout("\x1b[?1049h\x1b[?1000;1002;1006;2004h\x1b[?1036h");
    let _restore = RestoreModes;

    let mut app = wiring.into_app();
    app.menubar_bg = menubar_bg;
    app.menubar_fg = menubar_fg;

    // `--auto-connect`：缺省自动连本地回环并补随机昵称；未传 flag 跳过。
    if auto_connect {
        seed_autoconnect(
            &mut app,
            &wiring.run_command,
            &wiring.output_drain,
            &wiring.get_option,
            wiring.get_session.as_ref(),
        );
    }

    event_loop(&mut tui, &mut app, &mut vt_parser, &mut input_parser, wiring)
}

impl App {
    /// Whether a command is running or a deferred refresh is still queued.
    #[cfg_attr(not(feature = "enable-gui"), allow(dead_code))]
    pub(crate) fn is_busy(&self) -> bool {
        let running = self.worker.as_ref().map(|w| w.is_running()).unwrap_or(false);
        running
            || self.pending_roster
            || self.pending_sessions
            || self.pending_plugins
            || self.pending_ui
    }

    /// Start the background command worker (串行执行，不阻塞 UI 线程).
    pub(crate) fn attach_worker(&mut self, run_command: RunCommandFn) {
        self.worker = Some(CommandWorker::spawn(run_command));
    }

    /// One per-frame step of the shared state machine: option snapshots, bottom
    /// fragments, queued pushes, live command output, finished jobs and deferred
    /// sidebar / registry refreshes. The TUI event loop and the GUI frame loop
    /// both call this, so both front-ends observe identical state transitions.
    pub(crate) fn pump(&mut self, w: &Wiring, groups: &mut Vec<MenuGroup>) {
        // 刷新连接态快照：会话设置优先，未设置回退全局。
        self.username = opt_get_effective(w.get_session.as_ref(), &w.get_option, "USERNAME");
        self.server = opt_get_effective(w.get_session.as_ref(), &w.get_option, "SERVER");
        self.prefer_cli = is_truthy(&opt_get_effective(
            w.get_session.as_ref(),
            &w.get_option,
            "PREFER_COMMAND_LINE",
        ));
        self.naked_commands = is_truthy(&opt_get_effective(
            w.get_session.as_ref(),
            &w.get_option,
            "PREFER_NAKED_COMMANDS",
        ));
        self.external_editor = is_truthy(&opt_get_effective(
            w.get_session.as_ref(),
            &w.get_option,
            "PREFER_EXTERNAL_EDITOR",
        ));
        self.refresh_registered_options();
        self.refresh_command_names();

        // View 注册表快照（#207）：当前 View 或 View 集合变化时重拉菜单 / 侧栏 /
        // 底部片段 / 输出组件。没有该符号的宿主（旧 core / 测试桩）保持手动快照。
        if w.list_views.is_some() {
            let latest = ui_registry::fetch_views(w.list_views.as_ref());
            if latest != self.views {
                self.views = latest;
                self.view_components =
                    ui_registry::fetch_view_components(w.get_view_components.as_ref());
                self.side_sections = ui_registry::fetch_side_sections(w.get_side_sections.as_ref());
                self.side_items = ui_registry::fetch_side_items(w.get_side_items.as_ref());
                for section in &self.side_sections {
                    self.side_open.entry(section.id.clone()).or_insert(section.default_open);
                }
                *groups = resolve_groups(w.get_menu_items.as_ref(), w.get_form_spec.as_ref());
            }
        }

        // Notification snapshots (#206): static stack + dynamic entries, refreshed
        // every frame so UI and GUI render the same core state.
        self.notification_frame = self.notification_frame.wrapping_add(1);
        if w.get_notifications.is_some() {
            self.notifications =
                crate::notifications::fetch_notifications(w.get_notifications.as_ref());
        }
        if w.get_dynamic_notifications.is_some() {
            self.dynamic_notifications = crate::notifications::fetch_dynamic_notifications(
                w.get_dynamic_notifications.as_ref(),
            );
        }

        // 把当前频点写入 cli-core 状态槽，供插件底部状态栏回调读取；再逐帧重取
        // 底部片段（回调按当前状态生成整行文本）。
        if let Some(set_freq) = self.set_current_freq {
            let freq = self.current_freq.clone().unwrap_or_default();
            set_freq(&freq.into());
        }
        self.bottom_fragments =
            ui_registry::fetch_bottom_fragments(w.get_bottom_fragments.as_ref())
                .into_iter()
                .map(|f| f.label)
                .collect();

        // 取积压推送。
        let pushes: Vec<safer_ffi::String> = unsafe { (w.take_pushes)() }.into();
        for p in pushes {
            let text = p.to_string();
            self.note_push(&text);
            self.push_line(text, LineKind::Push);
        }

        // 后台命令实时输出回流：逐帧取走 `print_content` 暂存的行，累积文本供命令
        // 完成后回填成员 / 侧栏快照。回显归属跟随当前 / 最近作业的静默标记。
        let worker_silent =
            self.worker.as_ref().map(|w| w.is_silent()).unwrap_or(self.silent_refresh);
        let drained: Vec<safer_ffi::String> = unsafe { (w.output_drain)() }.into();
        for d in drained {
            self.drain_background(&d.to_string(), worker_silent);
        }

        // 后台命令完成：取回结果消息并落地成员侧栏副作用。
        let finished = self.worker.as_ref().and_then(|worker| worker.take_result());
        if let Some(job) = finished {
            apply_job_result(self, job);
            if w.get_view_components.is_some() {
                self.view_components =
                    ui_registry::fetch_view_components(w.get_view_components.as_ref());
            }
        }

        // join/create/重连成功后拉取一次当前成员 roster。
        if self.pending_roster {
            let idle = self.worker.as_ref().map(|w| !w.is_running()).unwrap_or(true);
            if idle {
                self.pending_roster = false;
                run_argv(
                    self,
                    &w.run_command,
                    &w.output_drain,
                    &["show".to_string(), "active_users".to_string()],
                    true,
                    false,
                );
            }
        }

        // 会话集合变化后拉取一次会话列表，刷新侧栏当前 / 后台会话标注。
        if self.pending_sessions {
            let idle = self.worker.as_ref().map(|w| !w.is_running()).unwrap_or(true);
            if idle {
                self.pending_sessions = false;
                run_argv(
                    self,
                    &w.run_command,
                    &w.output_drain,
                    &["sessions".to_string(), "list".to_string()],
                    true,
                    false,
                );
            }
        }

        // 插件集合变化后刷新侧栏插件名 / 命名空间分组。
        if self.pending_plugins {
            let idle = self.worker.as_ref().map(|w| !w.is_running()).unwrap_or(true);
            if idle {
                self.pending_plugins = false;
                if self.get_all_plugins.is_some() {
                    self.reconcile_plugins_from_core();
                } else {
                    run_argv(
                        self,
                        &w.run_command,
                        &w.output_drain,
                        &["plugin".to_string(), "list".to_string()],
                        true,
                        false,
                    );
                }
            }
        }

        // 插件 / 命名空间装载或卸载后，重读 core 注册表：重建菜单组、重拉侧栏栏目 /
        // 条目模板并补齐栏目默认折叠态。
        if self.pending_ui {
            let idle = self.worker.as_ref().map(|w| !w.is_running()).unwrap_or(true);
            if idle {
                self.pending_ui = false;
                self.side_sections = ui_registry::fetch_side_sections(w.get_side_sections.as_ref());
                self.side_items = ui_registry::fetch_side_items(w.get_side_items.as_ref());
                for section in &self.side_sections {
                    self.side_open.entry(section.id.clone()).or_insert(section.default_open);
                }
                *groups = resolve_groups(w.get_menu_items.as_ref(), w.get_form_spec.as_ref());
            }
        }
    }
}

fn event_loop(
    tui: &mut Tui,
    app: &mut App,
    vt_parser: &mut vt::Parser,
    input_parser: &mut input::Parser,
    w: &Wiring,
) -> Result<()> {
    let mut groups = resolve_groups(w.get_menu_items.as_ref(), w.get_form_spec.as_ref());
    let mut was_busy = false;

    loop {
        // 每帧统一刷新：选项快照、补全来源、底部片段、积压推送、实时输出、
        // 后台作业结果与待回填的侧栏 / 注册表快照。GUI 前端复用同一入口。
        app.pump(w, &mut groups);

        // 外部 TUI 子进程占用终端期间：不读按键、不画帧、不写终端输出，
        // 把终端完全交给子进程；busy 复位后下一帧整屏重绘。
        let busy = w.terminal_busy.map(|f| unsafe { f() != 0 }).unwrap_or(false);

        // 刚从外部 TUI 子进程恢复：期间终端屏被子进程覆盖，内存帧仍是挂起前的
        // 旧帧，增量 diff 会误判整行未变而跳过输出。下一帧强制整屏重绘。
        if was_busy && !busy {
            tui.force_full_redraw();
        }
        was_busy = busy;

        // 读取一批输入（超时较短，便于定时拉取推送）。
        if !busy {
            let scratch = scratch_arena(None);
            let read_timeout =
                vt_parser.read_timeout().min(tui.read_timeout()).min(Duration::from_millis(100));
            let read = sys::read_stdin(&scratch, read_timeout);

            if let Some((resize, input)) = read {
                if let Some(size) = resize {
                    draw(
                        tui,
                        Some(Input::Resize(size)),
                        app,
                        &w.run_command,
                        &w.output_drain,
                        &groups,
                    );
                }

                let vt_iter = vt_parser.parse(&input);
                let mut input_iter = input_parser.parse(vt_iter);
                while let Some(input) = input_iter.next() {
                    draw(tui, Some(input), app, &w.run_command, &w.output_drain, &groups);
                }
            }
        }

        // 布局稳定前持续重绘。
        if !busy {
            // 定时刷新：即使本轮无按键 / resize，也重建一帧节点树，把回流的推送、
            // 实时输出、完成结果画进界面。否则新内容只改了 App 状态，要等下一次
            // 输入事件触发 draw 才会进入节点树并被 render 输出。
            draw(tui, None, app, &w.run_command, &w.output_drain, &groups);
            while tui.needs_settling() {
                draw(tui, None, app, &w.run_command, &w.output_drain, &groups);
            }
        }

        if app.exit {
            break;
        }

        if !busy {
            let scratch = scratch_arena(None);
            let output = tui.render(&scratch);
            sys::write_stdout(&output);
        }
    }

    Ok(())
}

impl App {
    pub(crate) fn ui_component_visible(&self, key: &str) -> bool {
        let Some(get) = self.get_option else { return true };
        let v = opt_get(&get, key).trim().to_ascii_lowercase();
        !matches!(v.as_str(), "no" | "off" | "false" | "0")
    }
    pub(crate) fn show_sidebar(&self) -> bool {
        self.ui_component_visible("SHOW_SIDEBAR")
    }
    pub(crate) fn show_statusbar(&self) -> bool {
        self.ui_component_visible("SHOW_STATUSBAR")
    }
    pub(crate) fn show_notification(&self) -> bool {
        self.ui_component_visible("SHOW_NOTIFICATION")
    }
    pub(crate) fn toggle_notification_open(&mut self) {
        self.notification_open = !self.notification_open;
    }
    pub(crate) fn remove_notification_by_id(&mut self, id: &str) {
        self.notifications.retain(|n| n.id != id);
        if let Some(f) = self.remove_notification {
            let _ = unsafe { f(&id.to_string().into()) };
        }
    }
    pub(crate) fn toggle_notification_by_id(&mut self, id: &str) {
        for n in &mut self.notifications {
            if n.id == id {
                n.expanded = !n.expanded;
                break;
            }
        }
        if let Some(f) = self.toggle_notification_expand {
            let _ = unsafe { f(&id.to_string().into()) };
        }
    }
    pub(crate) fn open_notification_full(&mut self, text: &str) {
        let lines: Vec<String> = text.lines().map(ToString::to_string).collect();
        self.open_info(crate::tr("dialog.notification.title").to_string(), lines);
    }
}

impl App {
    /// Apply a registered sidebar item click/activation action (#173).
    pub(crate) fn handle_side_action(
        &mut self,
        item: Option<&ui_registry::RegSideItem>,
        name: &str,
        namespace: &str,
        activated: bool,
    ) {
        let fill = |s: &str| fill_side_label(s, name, namespace);
        if activated {
            if let Some(cmd) = item.map(|t| fill(&t.double_cmd)).filter(|c| !c.trim().is_empty()) {
                match shell_words::split(&cmd) {
                    Ok(argv) if !argv.is_empty() => self.pending_side_cmd = Some(argv),
                    _ => {}
                }
            }
            return;
        }
        let text = match item.map(|t| fill(&t.click)).filter(|c| !c.trim().is_empty()) {
            Some(c) => c,
            None => format!("{name} "),
        };
        if self.dialog.is_none() {
            self.input.push_str(&text);
            self.refocus_input = true;
        }
    }
}

