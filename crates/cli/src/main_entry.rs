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
    // rc header directives have the lowest priority: read them before picking
    // the initial plugin and front end; explicit CLI flags still win.
    let rc_defaults = load_rc_defaults();
    let initial_plugin = initial_plugin_from_rc(&rc_defaults);
    let dylib = plugin_dylib_name(&initial_plugin);
    let load_res = load_plugin(&dylib.clone().into());
    if load_res.success != 1 {
        eprintln!(
            "Failed to load {initial_plugin} ({dylib}): exit_code={} msg={:?}",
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
    let args: Vec<String> = std::env::args().collect();
    let frontend = resolve_frontend(&args, rc_defaults.mode.as_deref());
    set_core_frontend_mode(frontend);
    apply_rc_files(&run_command, &mount_namespace, frontend);
    if frontend == "gui" {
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

    // `tc-cli --tui` or `# default mode = TUI`: edit-tui full-screen UI.
    if frontend == "tui" {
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

