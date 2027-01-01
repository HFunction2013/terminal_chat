/// 执行菜单动作。
pub(crate) fn run_action(
    app: &mut App,
    run_command: &RunCommandFn,
    output_drain: &OutputDrainFn,
    action: &Action,
) {
    match action {
        Action::Run(argv) => {
            execute_or_dialog(app, run_command, output_drain, argv);
        }
        Action::Form(spec) => {
            if needs_connection(spec.cmd.as_str()) && !app.connected() {
                app.push_line(crate::tr("tui.not_connected").to_string(), LineKind::Result);
            } else if app.prefer_cli {
                // 优先命令行：退回输入框预填前缀，交用户补全参数；
                // 同时清掉残留表单弹窗，避免浮层挡住输入框。
                app.dialog = None;
                app.input = spec.prefill.clone();
            } else {
                app.open_form(spec);
            }
        }
    }
}

/// 执行命令；若为 `connect` 且缺少 SERVER/USERNAME，改为打开配置弹窗。
fn execute_or_dialog(
    app: &mut App,
    run_command: &RunCommandFn,
    output_drain: &OutputDrainFn,
    argv: &[String],
) {
    // #209 行内选项前缀（`EDITOR=notepad editor`）：宿主只按去掉前缀后的有效
    // argv 做内置命令 / 表单 / 确认判断；临时覆盖的生效与还原在 cli-core。
    let (_, effective) = crate::input_route::split_inline_options(argv);
    let argv_eff = &effective;
    // 宿主内置命令（退出 / 清屏 / 版本信息等）在本地拦截，不进插件 FFI；
    // 否则 cli-core 会给未注册命令加 `std` 前缀，clap 匹配不到子命令而报错。
    if try_builtin(app, argv_eff) {
        return;
    }
    let wants_connect = argv_eff.first().map(|s| s == "connect").unwrap_or(false);
    if wants_connect {
        let server_arg = argv_eff.get(1).cloned().filter(|s| !s.trim().is_empty());
        if server_arg.is_none() && (app.server.is_empty() || app.username.is_empty()) {
            app.open_connect_dialog(None);
            return;
        }
        if server_arg.is_some() && app.username.is_empty() {
            app.open_connect_dialog(server_arg);
            return;
        }
    }
    // 需连接的云端命令：未连接时直接提示，不发 RPC、不弹表单。
    let cmd = argv_eff.first().map(|s| s.as_str()).unwrap_or("");
    if needs_connection(cmd) && !app.connected() {
        app.push_line(crate::tr("tui.not_connected").to_string(), LineKind::Result);
        return;
    }
    // 带参命令在命令行偏好关闭、且未带任何参数时，打开参数表单收集；
    // 已敲参数则按原样执行。命令行偏好开启时保持直接走命令行（见 #51 反向口径）。
    if !app.prefer_cli
        && !wants_connect
        && let Some(spec) = registry_form_spec(argv_eff, app.get_form_spec.as_ref())
    {
        let command_words = spec.cmd.split_whitespace().count();
        if argv_eff.len() <= command_words {
            app.open_form(&spec);
            return;
        }
    }
    // #209 D.3：多行文本优先外部编辑器（PREFER_EXTERNAL_EDITOR）关闭时，未带正文的
    // `msg` / `reply` 改走带滚动条的多行输入表单，而不是由插件拉起外部编辑器。
    if !app.external_editor
        && needs_message_form(argv_eff)
        && let Some(spec) = registry_form_spec(argv_eff, app.get_form_spec.as_ref())
    {
        app.open_form(&spec);
        prefill_message_users(app, argv_eff);
        return;
    }
    // 危险操作与 feedback 采集：先弹二次确认框，确认后再执行。
    if needs_confirm(cmd) {
        let argv = confirm_argv(cmd, argv);
        app.open_confirm(confirm_message(cmd, &argv), argv);
        return;
    }
    run_argv(app, run_command, output_drain, argv, false, false);
}

/// `msg` / `reply` 是否缺正文：缺正文时插件会回退到外部编辑器，宿主改弹多行表单。
fn needs_message_form(argv: &[String]) -> bool {
    let cmd = argv.first().map(|s| s.as_str()).unwrap_or("");
    if !matches!(cmd, "msg" | "reply") {
        return false;
    }
    let mut iter = argv.iter().skip(1);
    while let Some(tok) = iter.next() {
        match tok.as_str() {
            "-m" | "--message" => {
                return iter.next().map(|v| v.trim().is_empty()).unwrap_or(true);
            }
            _ => {
                if let Some(v) = tok.strip_prefix("--message=").or_else(|| tok.strip_prefix("-m="))
                {
                    return v.trim().is_empty();
                }
            }
        }
    }
    true
}

/// `msg <users...>` 走多行正文表单时，把已敲的收件人回填到第一个（users）字段。
fn prefill_message_users(app: &mut App, argv: &[String]) {
    if argv.first().map(|s| s.as_str()) != Some("msg") {
        return;
    }
    let Some(Dialog::Form(form)) = app.dialog.as_mut() else { return };
    if form.spec.fields.len() < 2 {
        return;
    }
    let users: Vec<&str> =
        argv.iter().skip(1).filter(|a| !a.starts_with('-')).map(String::as_str).collect();
    if !users.is_empty() {
        form.values[0] = users.join(" ");
    }
}

/// REPL 同款内置命令在 TUI 内的本地分发。
///
/// 返回 `true` 表示已本地处理，调用方无需再走 `run_command` FFI。
fn try_builtin(app: &mut App, argv: &[String]) -> bool {
    let cmd = argv.first().map(|s| s.as_str()).unwrap_or("");
    match cmd {
        "exit" | "quit" | "q" => {
            app.exit = true;
            true
        }
        "clear" => {
            app.log.clear();
            true
        }
        "version" => {
            let lines = crate::welcome_text(false).lines().map(String::from).collect();
            app.present_info(crate::tr("menu.help.about").to_string(), lines);
            true
        }
        "build_info" => {
            let lines = crate::build_info_text().lines().map(String::from).collect();
            app.present_info(crate::tr("dialog.build_info").to_string(), lines);
            true
        }
        "about" => {
            let mut lines: Vec<String> =
                crate::welcome_text(false).lines().map(String::from).collect();
            lines.push(String::new());
            lines.extend(crate::build_info_text().lines().map(String::from));
            app.present_info(crate::tr("menu.help.about").to_string(), lines);
            true
        }
        "copyright" => {
            app.present_info(
                crate::tr("menu.help.copyright").to_string(),
                vec![crate::copyright_text()],
            );
            true
        }
        "license" => {
            let lines: Vec<String> = crate::license_text().lines().map(String::from).collect();
            app.present_info(crate::tr("menu.help.license").to_string(), lines);
            true
        }
        "coffee" => {
            app.push_line(COFFEE_ART.to_string(), LineKind::Result);
            true
        }
        "saying" => match crate::saying_text() {
            Some(msg) => {
                app.push_line(msg, LineKind::Result);
                true
            }
            None => {
                app.push_line(crate::tr("repl.saying_error").to_string(), LineKind::System);
                true
            }
        },
        "help" => {
            let lines: Vec<String> =
                crate::builtin_help_lines().into_iter().map(String::from).collect();
            app.present_info(crate::tr("menu.help.help").to_string(), lines);
            true
        }
        "history" => {
            // `setg HISTORY_FILE` 可能刚把历史换了文件：先对齐再读（#198）。
            app.sync_history_path();
            match crate::history::parse_query(&argv[1..]) {
                // `history` / `history list` 列出全部，`history <N>` 只看最近 N 条，
                // `history search <kw>` 按关键字过滤（#197）；仅当前进程看到的文件内容。
                Some(query) if query == crate::history::Query::Clear => {
                    // `history clear` 同时抹掉内存与文件，二者不能只清一边。
                    app.history.clear();
                    app.history_idx = None;
                    if let Some(path) = app.history_path.clone() {
                        crate::history::clear(&path);
                    }
                    app.push_line(crate::tr("history.cleared").to_string(), LineKind::Result);
                }
                Some(query) => {
                    let rows = crate::history::rows(&app.history, &query);
                    if !rows.is_empty() {
                        app.present_info(crate::tr("history.title").to_string(), rows);
                    } else if app.history.is_empty() {
                        app.push_line(crate::tr("history.empty").to_string(), LineKind::System);
                    } else {
                        app.push_line(crate::tr("history.no_match").to_string(), LineKind::System);
                    }
                }
                None => app.push_line(crate::tr("history.usage").to_string(), LineKind::System),
            }
            true
        }
        // 终端动画命令依赖 REPL 的清屏 / 帧循环，全屏 TUI 内不适用。
        "banner" | "train" => {
            app.push_line(crate::tr("tui.animated_in_tui").replace("{cmd}", cmd), LineKind::System);
            true
        }
        // `sleep` 占用事件循环，不适合在全屏 TUI 内运行；编辑器经后台 worker
        // 拉起，前后由终端钩子离开 / 重进 alt 屏（见 #70）。
        "sleep" => {
            app.push_line(crate::tr("tui.sleep_in_tui").to_string(), LineKind::System);
            true
        }
        _ => false,
    }
}

const COFFEE_ART: &str = r"                  ( (
                   ) )
                 ........
                 |      |]
                 \      /
                  `----'
Because everyone deserves a good cup of coffee.";

/// 弹窗当前阶段确认：推进到下一阶段，或回填选项后执行 `connect`。
pub(crate) fn dialog_advance(
    app: &mut App,
    run_command: &RunCommandFn,
    output_drain: &OutputDrainFn,
) {
    let Some(d) = app.dialog.as_mut() else { return };
    match d {
        Dialog::Form(form) => {
            let field = &form.spec.fields[form.focus];
            let value = form.values[form.focus].trim();
            // 必填字段留空时停留在当前字段，不推进。
            if field.required && value.is_empty() {
                return;
            }
            if form.focus + 1 < form.spec.fields.len() {
                form.focus += 1;
                app.refocus_input = true;
            } else {
                finish_form(app, run_command, output_drain);
            }
        }
        Dialog::Confirm { .. } => finish_confirm(app, run_command, output_drain),
        Dialog::Info { .. } => {}
    }
}

/// Move focus between fields in the unified multi-field form. Does not
/// validate the current field: Enter validates/advances, Tab is free browsing.
pub(crate) fn form_move_focus(app: &mut App, delta: isize) {
    let Some(Dialog::Form(form)) = app.dialog.as_mut() else { return };
    let len = form.spec.fields.len();
    if len == 0 {
        return;
    }
    let next = (form.focus as isize + delta).rem_euclid(len as isize) as usize;
    if next != form.focus {
        form.focus = next;
        app.completions.clear();
        app.comp_idx = 0;
        app.comp_scroll = 0;
        app.completion_active = false;
        app.refocus_input = true;
    }
}

/// 确认后要执行的 argv：`feedback` 在确认路径上补 `--confirm`，让插件走
/// "投递已暂存报告"分支，而不是再采集一次（#184）。
pub(crate) fn confirm_argv(cmd: &str, argv: &[String]) -> Vec<String> {
    let mut out = argv.to_vec();
    if cmd == "feedback" && !out.iter().any(|a| a == "--confirm") {
        out.push("--confirm".into());
    }
    out
}

/// 确认框通过：执行原待提交 argv。
pub(crate) fn finish_confirm(
    app: &mut App,
    run_command: &RunCommandFn,
    output_drain: &OutputDrainFn,
) {
    let Some(Dialog::Confirm { argv, .. }) = app.dialog.take() else { return };
    run_argv(app, run_command, output_drain, &argv, false, false);
}

/// 生成 `hf` + 两位随机小写字母的昵称（如 `hfqx`）。
/// 自动连接种子：缺省连本地回环 `127.0.0.1:50051`，并补一个随机昵称。
/// 已显式设置的 `SERVER` / `USERNAME` 不被覆盖。
pub(crate) fn seed_autoconnect(
    app: &mut App,
    run_command: &RunCommandFn,
    output_drain: &OutputDrainFn,
    get_option: &GetOptionFn,
    get_session: Option<&GetOptionFn>,
) {
    let server = opt_get_effective(get_session, get_option, "SERVER");
    let username = opt_get_effective(get_session, get_option, "USERNAME");
    for argv in seed_argv(&server, &username) {
        run_argv(app, run_command, output_drain, &argv, false, true);
    }
}

/// Persist the unified connect form values through `setg` and then run
/// `connect` (queued so the settings take effect before the RPC).
pub(crate) fn finish_connect_form(
    app: &mut App,
    run_command: &RunCommandFn,
    output_drain: &OutputDrainFn,
    vals: &[String],
) {
    let val = |i: usize| vals.get(i).map(|s| s.trim()).unwrap_or("");
    let server = val(0);
    if !server.is_empty() {
        let (host, port) = split_host_port(server);
        if !host.is_empty() {
            run_argv(
                app,
                run_command,
                output_drain,
                &["setg".to_string(), "SERVER".to_string(), host],
                false,
                true,
            );
        }
        if let Some(p) = port {
            run_argv(
                app,
                run_command,
                output_drain,
                &["setg".to_string(), "PORT".to_string(), p],
                false,
                true,
            );
        }
    }
    let username = val(1);
    if !username.is_empty() {
        run_argv(
            app,
            run_command,
            output_drain,
            &["setg".to_string(), "USERNAME".to_string(), username.to_string()],
            false,
            true,
        );
    }
    let verify = val(2);
    if !verify.is_empty() {
        let normalized = match verify.to_ascii_lowercase().as_str() {
            "on" | "yes" | "true" | "1" => "on",
            "off" | "no" | "false" | "0" => "off",
            _ => verify,
        };
        run_argv(
            app,
            run_command,
            output_drain,
            &[
                "setg".to_string(),
                "VERIFY_SERVER_CERTIFICATE".to_string(),
                normalized.to_string(),
            ],
            false,
            true,
        );
    }
    let ca = val(3);
    if !ca.is_empty() {
        run_argv(
            app,
            run_command,
            output_drain,
            &["setg".to_string(), "SERVER_CA_CERTIFICATE".to_string(), ca.to_string()],
            false,
            true,
        );
    }
    let password = val(4);
    if !password.is_empty() {
        run_argv(
            app,
            run_command,
            output_drain,
            &["setg".to_string(), "SERVER_PASSWORD".to_string(), password.to_string()],
            false,
            true,
        );
    }
    run_argv(app, run_command, output_drain, &["connect".to_string()], false, true);
}

/// 按命令名把表单字段值组装成 argv（纯函数，便于单测）。
pub(crate) fn form_argv(spec: &FormSpec, vals: &[String]) -> Vec<String> {
    let trimmed: Vec<String> = vals.iter().map(|s| s.trim().to_string()).collect();
    let opt = |i: usize| trimmed.get(i).filter(|s| !s.is_empty()).cloned();

    match spec.cmd.as_str() {
        "join_freq" => {
            let mut argv = vec!["join_freq".to_string()];
            if let Some(freq) = opt(0) {
                argv.push(freq);
            }
            if let Some(pw) = opt(1) {
                argv.push(pw);
            }
            argv
        }
        "workspace switch" => {
            let mut argv = vec!["workspace".to_string().into(), "switch".to_string().into()];
            if let Some(v) = opt(0) {
                argv.push(v);
            }
            argv
        }
        "workspace new" => {
            let mut argv = vec!["workspace".to_string().into(), "new".to_string().into()];
            if let Some(v) = opt(0) {
                argv.push(v);
            }
            argv
        }
        "create_freq" => {
            let mut argv = vec!["create_freq".to_string().into()];
            if let Some(v) = opt(0) {
                argv.push(v);
            }
            if let Some(pw) = opt(1) {
                argv.push(pw);
            }
            argv
        }
        "msg" => {
            let mut argv = vec!["msg".to_string().into()];
            if let Some(users) = opt(0) {
                argv.extend(shell_words::split(&users).unwrap_or_else(|_| vec![users]));
            }
            if let Some(msg) = opt(1) {
                argv.push("-m".into());
                argv.push(msg);
            }
            argv
        }
        "reply" => {
            let mut argv = vec!["reply".to_string().into()];
            if let Some(msg) = opt(0) {
                argv.push("-m".into());
                argv.push(msg);
            }
            argv
        }
        "call" | "mute" | "unmute" | "ignore" | "kick" | "ban" | "rm" | "unban" | "unignore"
        | "op" | "deop" | "trop" | "user_info" | "mkdir" | "cd" | "checksum" | "file_info"
        | "cancel" | "get" | "getg" | "unset" | "unsetg" => {
            let mut argv = vec![spec.cmd.clone()];
            if let Some(a) = opt(0) {
                argv.push(a);
            }
            argv
        }
        "ls" => {
            let mut argv = vec!["ls".to_string().into()];
            if let Some(d) = opt(0) {
                argv.push(d);
            }
            argv
        }
        "freq_info" => {
            let mut argv = vec!["freq_info".to_string().into()];
            if let Some(f) = opt(0) {
                argv.push(f);
            }
            argv
        }
        "set" => {
            let mut argv = vec!["set".to_string().into()];
            if let Some(k) = opt(0) {
                argv.push(k);
            }
            if let Some(v) = opt(1) {
                argv.push(v);
            }
            argv
        }
        "setg" => {
            let mut argv = vec!["setg".to_string().into()];
            if let Some(k) = opt(0) {
                argv.push(k);
            }
            if let Some(v) = opt(1) {
                argv.push(v);
            }
            argv
        }
        "schedule_msg" => {
            let mut argv = vec!["schedule_msg".to_string().into()];
            if let Some(time) = opt(0) {
                argv.push(time);
            }
            if let Some(users) = opt(2) {
                argv.extend(shell_words::split(&users).unwrap_or_else(|_| vec![users]));
            }
            if let Some(msg) = opt(1) {
                argv.push("-m".into());
                argv.push(msg);
            }
            argv
        }
        "upload" => {
            let mut argv = vec!["upload".to_string().into()];
            if let Some(local) = opt(0) {
                argv.push(local);
            }
            if let Some(remote) = opt(1) {
                argv.push(remote);
            }
            argv
        }
        "download" => {
            let mut argv = vec!["download".to_string().into()];
            if let Some(remote) = opt(0) {
                argv.push(remote);
            }
            if let Some(local) = opt(1) {
                argv.push(local);
            }
            argv
        }
        "mv" | "cp" => {
            let mut argv = vec![spec.cmd.clone()];
            if let Some(a) = opt(0) {
                argv.push(a);
            }
            if let Some(b) = opt(1) {
                argv.push(b);
            }
            argv
        }
        "load" => {
            let mut argv = vec!["load".to_string().into(), "plugin".to_string().into()];
            if let Some(p) = opt(0) {
                argv.push(p);
            }
            argv
        }
        "unload" => {
            let mut argv = vec!["unload".to_string().into(), "plugin".to_string().into()];
            if let Some(p) = opt(0) {
                argv.push(p);
            }
            argv
        }
        "load namespace" => {
            let mut argv = vec!["load".to_string().into(), "namespace".to_string().into()];
            if let Some(ns) = opt(0) {
                argv.push(ns);
            }
            argv
        }
        "unload namespace" => {
            let mut argv = vec!["unload".to_string().into(), "namespace".to_string().into()];
            if let Some(ns) = opt(0) {
                argv.push(ns);
            }
            argv
        }
        "shell" => {
            let mut argv = vec!["shell".to_string().into()];
            if let Some(cmd) = opt(0) {
                argv.extend(shell_words::split(&cmd).unwrap_or_else(|_| vec![cmd]));
            }
            argv
        }
        _ => {
            // Auto-derived forms carry per-field flag/split metadata from
            // commands.yaml; assemble them generically.
            let mut argv: Vec<String> = spec
                .cmd
                .split_whitespace()
                .map(str::to_string)
                .collect();
            for (i, field) in spec.fields.iter().enumerate() {
                let Some(v) = opt(i) else { continue };
                if field.flag.is_empty() {
                    if field.split {
                        argv.extend(
                            shell_words::split(&v).unwrap_or_else(|_| vec![v.clone()]),
                        );
                    } else {
                        argv.push(v);
                    }
                } else {
                    argv.push(field.flag.clone());
                    if field.split {
                        argv.extend(shell_words::split(&v).unwrap_or_else(|_| vec![v.clone()]));
                    } else {
                        argv.push(v);
                    }
                }
            }
            argv
        }
    }
}

/// 表单完成：按命令名把收集到的字段组装成 argv 并执行。
pub(crate) fn finish_form(app: &mut App, run_command: &RunCommandFn, output_drain: &OutputDrainFn) {
    if let Some(Dialog::Form(form)) = app.dialog.as_mut() {
        if let Some(idx) = form
            .spec
            .fields
            .iter()
            .enumerate()
            .find(|(i, f)| f.required && form.values[*i].trim().is_empty())
            .map(|(i, _)| i)
        {
            form.focus = idx;
            app.refocus_input = true;
            return;
        }
    }
    let Some(Dialog::Form(form)) = app.dialog.take() else { return };
    // 多行字段在 Windows 上经 TextBuffer 回读为 CRLF；提交前统一成 LF，
    // 保证消息文本跨平台一致（#209 D.3 / CI Windows 修复）。
    let vals: Vec<String> =
        form.values.iter().map(|s| s.replace("\r\n", "\n").trim().to_string()).collect();
    if form.spec.cmd == "connect" {
        finish_connect_form(app, run_command, output_drain, &vals);
        return;
    }
    let argv = form_argv(&form.spec, &vals);
    let cmd = argv.first().map(|s| s.as_str()).unwrap_or("");
    if needs_confirm(cmd) {
        let argv = confirm_argv(cmd, &argv);
        app.open_confirm(confirm_message(cmd, &argv), argv);
        return;
    }
    run_argv(app, run_command, output_drain, &argv, false, false);
}

/// 提交输入框内容为命令。
pub(crate) fn submit(app: &mut App, run_command: &RunCommandFn, output_drain: &OutputDrainFn) {
    let cmd = app.input.trim().to_string();
    app.input.clear();
    app.completion_active = false;
    if cmd.is_empty() {
        return;
    }
    app.history_idx = None;
    if !crate::history::is_history_builtin(&cmd) {
        // `setg HISTORY_FILE` 之后提交的命令要写进新文件（#198）。
        app.sync_history_path();
        app.history.push(cmd.clone());
        // Keep the in-memory ring as deep as the file it mirrors, so a long
        // session cannot grow it without bound.
        if app.history.len() > crate::history::MAX_ENTRIES {
            let cut = app.history.len() - crate::history::MAX_ENTRIES;
            app.history.drain(..cut);
        }
        if let Some(path) = app.history_path.clone() {
            crate::history::append(&path, &cmd);
        }
    }
    // #209：按 PREFER_NAKED_COMMANDS 决定输入是命令还是字面消息；字面消息走
    // 当前 View（暂为 cli-standard 的 main 布局）的默认动作——发到当前频点全体。
    let argv: Vec<String> = match crate::input_route::route_input(&cmd, app.naked_commands) {
        Some(crate::input_route::Routed::Message(text)) => crate::input_route::message_argv(text),
        Some(crate::input_route::Routed::Command(line)) => {
            shell_words::split(&line).unwrap_or_else(|_| vec![line.clone()])
        }
        None => return,
    };
    execute_or_dialog(app, run_command, output_drain, &argv);
}

/// 在 TUI 内同步执行命令，输出回显到聊天记录（不退出全屏）。
///
/// `queued` 用于内部批量序列（debug 种子、连接对话框回填）：这些命令必须按序
/// 串行执行，投递时不判 worker busy、不被单槽拒绝；用户主动敲入的命令保持
/// busy 拒绝口径（`queued = false`）。
pub(crate) fn run_argv(
    app: &mut App,
    run_command: &RunCommandFn,
    output_drain: &OutputDrainFn,
    argv: &[String],
    background: bool,
    queued: bool,
) {
    // 静默只作用于后台自动回填投递；用户主动敲入的命令（即使是列表查询）
    // 仍正常回显到输出区。
    let silent = background && is_silent_refresh(argv);

    // 有后台 worker：投递到 worker 线程串行执行，不阻塞 UI；实时输出由事件循环
    // 每帧 drain 回流，完成结果在事件循环里取回（见 `apply_job_result`）。
    if let Some(worker) = app.worker.clone() {
        // worker 仍在跑上一条作业：本次投递被拒，保留在跑作业的静默归属，
        // 不用新命令的口径覆盖全局标志。内部批量序列走排队口径，不判 busy。
        if !queued && worker.is_running() {
            if !silent {
                app.push_line(crate::tr("tui.worker_busy").to_string(), LineKind::System);
            }
            return;
        }
        // 入队前清走上一条命令残留在 FFI 输出缓冲的行；残留并入回填文本，
        // 不回显到输出区，避免跨命令帧间泄漏。排队序列的前一条仍在跑，缓冲
        // 归属在跑作业，跳过本次 drain，残留由事件循环在作业完成后回流。
        if !queued {
            let drained: Vec<safer_ffi::String> = unsafe { output_drain() }.into();
            let leftover: Vec<String> = drained.iter().map(|s| s.to_string()).collect();
            app.worker_output.clear();
            for line in &leftover {
                app.worker_output.push_str(line);
                app.worker_output.push('\n');
            }
        }
        app.silent_refresh = silent;
        if !silent {
            let display = argv.join(" ");
            app.push_line(format!("tc> {display}"), LineKind::Cmd);
        }
        worker.submit(argv.to_vec(), silent);
        app.follow_latest();
        return;
    }

    // 无 worker（测试桩 / 回退路径）：保持旧的同步执行。
    app.silent_refresh = silent;
    if !silent {
        let display = argv.join(" ");
        app.push_line(format!("tc> {display}"), LineKind::Cmd);
    }
    run_argv_sync(app, run_command, output_drain, argv, silent);
}

/// 同步执行命令（worker 缺失时的回退路径，行为与历史一致）。
fn run_argv_sync(
    app: &mut App,
    run_command: &RunCommandFn,
    output_drain: &OutputDrainFn,
    argv: &[String],
    silent: bool,
) {
    let args_ffi: safer_ffi::vec::Vec<safer_ffi::String> =
        argv.iter().map(|s| s.as_str().into()).collect::<Vec<_>>().into();
    let result = run_command(&args_ffi);

    // 取回 TUI 模式下由 `print_content` 暂存的命令同步输出。
    let drained: Vec<safer_ffi::String> = unsafe { output_drain() }.into();
    let drained: Vec<String> = drained.iter().map(|s| s.to_string()).collect();
    let drained_text = drained.join("\n");

    if result.code != 0 {
        if !silent {
            if !result.message.is_empty() {
                app.push_line(result.message.to_string(), LineKind::Result);
            }
            for line in &drained {
                app.push_line(line.clone(), LineKind::Result);
            }
        }
        app.follow_latest();
        return;
    }

    if !silent {
        for line in &drained {
            app.push_line(line.clone(), LineKind::Result);
        }
        if !result.message.is_empty() {
            app.push_line(result.message.to_string(), LineKind::Result);
        }
    }

    apply_member_side_effects(app, argv, &drained_text, result.code == 0);
    app.follow_latest();
}

/// 判断命令是否为回填型后台刷新：结果已由对应侧栏栏目展示，不在输出区重复回显
/// 命令行、实时输出或结果消息（输出仍累积到 `worker_output` 供快照回填）。
fn is_silent_refresh(argv: &[String]) -> bool {
    let (_, eff) = crate::input_route::split_inline_options(argv);
    let mut parts = eff.iter().map(|s| s.as_str());
    match parts.next() {
        Some("show") => matches!(parts.next(), Some("active_users") | Some("plugins")),
        Some("plugin") => parts.next() == Some("list"),
        Some("sessions") => argv.get(1).map(|s| s.as_str()) == Some("list"),
        _ => false,
    }
}

/// 命令完成后对成员侧栏的本地回填/清空（同步路径与后台完成回调共用）。
/// `success` 为命令返回码是否为 0；成员 / 会话等 roster 拉取仅在成功时触发，
/// 插件 / 命名空间变更则不论成败都重拉快照。
fn apply_member_side_effects(app: &mut App, argv: &[String], drained_text: &str, success: bool) {
    let (_, effective) = crate::input_route::split_inline_options(argv);
    let argv = &effective;
    let cmd = argv.first().map(|s| s.as_str()).unwrap_or("");
    // `freq_info` / `show active_users` 返回成员列表，回填侧栏。
    if argv.iter().any(|a| a == "freq_info" || a == "active_users") {
        app.reconcile_members(drained_text);
    }
    let has_interact = argv.get(1).map(|s| s.as_str()) == Some("interact");
    let has_kill = argv.get(1).map(|s| s.as_str()) == Some("kill");
    // `sessions list` 返回会话列表，回填侧栏会话快照（切换 / 丢弃子命令不回填）。
    if cmd == "sessions" && !has_interact && !has_kill {
        app.reconcile_sessions(drained_text);
    }
    // `plugin list` / `show plugins` 返回插件列表，回填侧栏插件名 / 命名空间分组。
    let is_plugin_list = (cmd == "plugin" && argv.iter().any(|a| a == "list"))
        || (cmd == "show" && argv.iter().any(|a| a == "plugins"));
    if is_plugin_list {
        app.reconcile_plugins(drained_text);
    }
    // 插件 / 命名空间装载或卸载后，重拉插件列表刷新侧栏分组，并重读 core
    // 注册表刷新菜单组与侧栏栏目 / 条目模板（卸载插件注册项已在 core 侧注销）。
    // 不论命令是否报成功都置位：namespace 卸载匹配 0 个插件时同样需要刷新快照，
    // 否则侧栏 / 补全会残留已不存在的插件与命名空间。
    if matches!(cmd, "plugin" | "namespace" | "load" | "unload") {
        app.pending_plugins = true;
        app.pending_ui = true;
    }
    // `setg LANGUAGE <zh|en>` 切换界面语言：core 现场解析，下一空闲帧重读
    // 菜单 / 表单 / 侧栏注册表刷新译文；底部片段逐帧回调重取，无需额外置位。
    if cmd == "setg" && argv.get(1).map(|s| s.as_str()) == Some("LANGUAGE") {
        app.pending_ui = true;
    }
    // 频点快照只在成功后切换：失败的命令不改状态栏（#210）。
    if success {
        app.note_freq_success(argv);
    }
    // 加入 / 创建频点后，把自己记入成员侧栏；他人由 join/leave/msg 推送维护。
    if matches!(cmd, "join_freq" | "create_freq") {
        let me = app.username.clone();
        if !me.is_empty() {
            app.add_member(&me);
        }
        // 成功后再拉取一次当前 roster，补齐加入前已在频点的成员（不只靠后续推送）。
        if success {
            app.pending_roster = true;
            app.pending_sessions = true;
        }
    }
    // 重连成功后同样拉取一次 roster，恢复此前所在频点的成员快照。
    if success && cmd == "connect" {
        app.pending_roster = true;
        app.pending_sessions = true;
    }
    // 离开 / 解散频点后清空成员列表，并刷新会话列表。
    if matches!(cmd, "leave_freq" | "disband") {
        app.members.clear();
        app.pending_roster = false;
        app.pending_sessions = true;
    }
    // `sessions interact <freq>` 切换到后台频点：清掉上一个频点的残留成员，成功后
    // 重拉目标频点 roster；不清空会在侧栏留下旧频点成员。
    if cmd == "sessions" {
        if has_interact && success {
            app.members.clear();
            app.pending_roster = true;
        }
        if (has_interact || has_kill) && success {
            app.pending_sessions = true;
        }
    }
    // 挂起 / 恢复后台会话后会话集合变化，刷新会话列表。
    if success && matches!(cmd, "background" | "foreground") {
        app.pending_sessions = true;
    }
    // 改成员集合 / 权限标记的管理命令成功后重拉 roster：被踢 / 被封者从侧栏
    // 移除，op/deop/trop 的权限标记同步刷新。mute/ignore 不改成员集合，不拉。
    if success && matches!(cmd, "kick" | "ban" | "unban" | "op" | "deop" | "trop") {
        app.pending_roster = true;
    }
}

/// 后台命令完成：取回结果消息并落地成员侧栏副作用。
pub(crate) fn apply_job_result(app: &mut App, job: JobResult) {
    let drained_text = app.worker_output.clone();
    app.worker_output.clear();

    // 结果消息是否回显以该作业自身的静默归属为准，不依赖可能被后续命令覆盖的全局标志。
    if !job.silent {
        if job.code != 0 {
            if !job.message.is_empty() {
                app.push_line(job.message, LineKind::Result);
            }
        } else if !job.message.is_empty() {
            app.push_line(job.message, LineKind::Result);
        }
    }

    apply_member_side_effects(app, &job.argv, &drained_text, job.code == 0);
    app.silent_refresh = false;
    app.follow_latest();
}

