    use super::*;

    static RUN_CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    extern "C" fn stub_run(_: &safer_ffi::Vec<safer_ffi::String>) -> cli_core_types::Result {
        RUN_CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        cli_core_types::Result::default()
    }
    extern "C" fn stub_connected(out: Out<'_, i32>) -> cli_core_types::Result {
        out.write(1);
        cli_core_types::Result::success()
    }
    unsafe extern "C" fn stub_drain() -> safer_ffi::vec::Vec<safer_ffi::String> {
        Vec::new().into()
    }
    /// Records the argv of every command that actually runs (test helper).
    static RAN_ARGV: std::sync::Mutex<Vec<Vec<String>>> = std::sync::Mutex::new(Vec::new());
    extern "C" fn record_run(argv: &safer_ffi::Vec<safer_ffi::String>) -> cli_core_types::Result {
        let argv: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
        RAN_ARGV.lock().unwrap().push(argv);
        cli_core_types::Result::default()
    }
    const RECORD_RUN: RunCommandFn = record_run;

    const STUB_RUN: RunCommandFn = stub_run;
    const STUB_DRAIN: OutputDrainFn = stub_drain;
    const STUB_CONNECTED: IsConnectedFn = stub_connected;

    /// 注册表表单规格桩：仅返回 `STUB_FORM_CMDS` 内登记命令的桩规格。
    static STUB_FORM_CMDS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    extern "C" fn stub_form_spec(
        cmd: &safer_ffi::String,
        out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
    ) -> cli_core_types::Result {
        let registered = STUB_FORM_CMDS.lock().unwrap().clone();
        let rows: Vec<safer_ffi::String> = if registered.iter().any(|c| c == &cmd.to_string()) {
            vec![format!("SPEC|Stub|{cmd}|{cmd} ").into(), "FIELD|Value:|1|0|0".into()]
        } else {
            Vec::new()
        };
        out.write(rows.into());
        cli_core_types::Result::success()
    }
    const STUB_FORM_SPEC: ui_registry::GetFormSpecFn = stub_form_spec;

    /// 测试用字段桩：自由文本类别。
    fn stub_field(required: bool, secret: bool) -> FormField {
        FormField {
            label: String::new(),
            required,
            secret,
            kind: FieldKind::Plain,
            flag: String::new(),
            split: false,
        }
    }

    /// 测试用表单规格桩：标题留空，仅携带命令名 / 前缀 / 字段。
    fn stub_spec(cmd: &str, prefill: &str, fields: Vec<FormField>) -> FormSpec {
        FormSpec {
            title: String::new(),
            cmd: cmd.to_string(),
            prefill: prefill.to_string(),
            fields,
        }
    }

    static INTERRUPT_CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    extern "C" fn stub_set_interrupted(_: bool) -> cli_core_types::Result {
        INTERRUPT_CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        cli_core_types::Result::success()
    }
    const STUB_SET_INT: SetInterruptedFn = stub_set_interrupted;

    static SESSION_OPT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
    static GLOBAL_OPT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
    // 上述桩为共享静态：相关用例须串行，避免并行交错覆盖取值。
    static OPT_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    extern "C" fn stub_session_option(
        _: &safer_ffi::String,
        out: Out<'_, TaggedOption<safer_ffi::String>>,
    ) -> cli_core_types::Result {
        let val = SESSION_OPT.lock().unwrap().clone();
        out.write(val.map(|v| v.into()).into());
        cli_core_types::Result::success()
    }
    extern "C" fn stub_global_option(
        _: &safer_ffi::String,
        out: Out<'_, TaggedOption<safer_ffi::String>>,
    ) -> cli_core_types::Result {
        let val = GLOBAL_OPT.lock().unwrap().clone();
        out.write(val.map(|v| v.into()).into());
        cli_core_types::Result::success()
    }
    const STUB_SESSION: GetOptionFn = stub_session_option;
    const STUB_GLOBAL: GetOptionFn = stub_global_option;

    // ---- 命令表 / 子命令 / 参数规格 / 自定义概念补全桩（对齐 core 查询符号） ----

    static STUB_COMMANDS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    extern "C" fn stub_list_commands(
        out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
    ) -> cli_core_types::Result {
        let rows: Vec<safer_ffi::String> =
            STUB_COMMANDS.lock().unwrap().iter().map(|s| s.clone().into()).collect();
        out.write(rows.into());
        cli_core_types::Result::success()
    }
    const STUB_LIST_COMMANDS: ListCommandsFn = stub_list_commands;

    static STUB_SUBS: std::sync::Mutex<Vec<(String, Vec<String>)>> =
        std::sync::Mutex::new(Vec::new());
    extern "C" fn stub_list_subcommands(
        parent: &safer_ffi::String,
        out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
    ) -> cli_core_types::Result {
        let subs = STUB_SUBS
            .lock()
            .unwrap()
            .iter()
            .find(|(p, _)| p == &parent.to_string())
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        let rows: Vec<safer_ffi::String> = subs.iter().map(|s| s.clone().into()).collect();
        out.write(rows.into());
        cli_core_types::Result::success()
    }
    const STUB_SUBS_FN: ListSubcommandsFn = stub_list_subcommands;

    static STUB_OPTION_VALUE_ROWS: std::sync::Mutex<Vec<(String, Vec<String>)>> =
        std::sync::Mutex::new(Vec::new());
    extern "C" fn stub_option_values(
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
    const STUB_OPTION_VALUES: GetOptionValuesFn = stub_option_values;

    /// 参数规格桩表：`(命令路径, 参数序号, 内置类别序号, 自定义类型名)`。
    static STUB_ARG_SPEC: std::sync::Mutex<Vec<(String, i32, i32, String)>> =
        std::sync::Mutex::new(Vec::new());
    extern "C" fn stub_arg_spec(
        path: &safer_ffi::String,
        arg_index: &i32,
        out: Out<'_, safer_ffi::String>,
    ) -> cli_core_types::Result {
        let table = STUB_ARG_SPEC.lock().unwrap().clone();
        let parts: Vec<&str> = path.split_whitespace().collect();
        // 模拟 core 最长前缀截断：在表内命令路径中取与入参前缀匹配最长的一条。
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
    const STUB_ARG_SPEC_FN: ArgSpecFn = stub_arg_spec;

    static STUB_CUSTOM: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    extern "C" fn stub_complete_arg(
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
    const STUB_COMPLETE_ARG: CompleteArgHostFn = stub_complete_arg;

    /// 给 App 装入命令表 / 子命令 / 参数规格 / 自定义补全桩。
    fn stub_command_table(app: &mut App) {
        app.list_commands = Some(STUB_LIST_COMMANDS);
        app.list_subcommands = Some(STUB_SUBS_FN);
        app.arg_spec = Some(STUB_ARG_SPEC_FN);
        app.complete_arg = Some(STUB_COMPLETE_ARG);
    }

    fn set_session(v: Option<&str>) {
        *SESSION_OPT.lock().unwrap() = v.map(|s| s.to_string());
    }
    fn set_global(v: Option<&str>) {
        *GLOBAL_OPT.lock().unwrap() = v.map(|s| s.to_string());
    }

    #[test]
    fn reconcile_parses_freq_info_members() {
        let mut app = App::new();
        app.reconcile_members(
            "Freq:    test\nCreator: alice (1.2.3.4)\nMembers: 2/inf\nPassword: no\n  - bob (5.6.7.8)",
        );
        assert_eq!(app.members, vec!["alice".to_string(), "bob".to_string()]);
    }

    #[test]
    fn reconcile_parses_active_users_and_skips_summary() {
        let mut app = App::new();
        app.reconcile_members(
            "  alice   AliceA  @+\n  bob     BobB    away\n2 user(s) in freq `test`",
        );
        assert_eq!(app.members, vec!["AliceA".to_string(), "BobB".to_string()]);
    }

    #[test]
    fn reconcile_parses_session_list_current_and_background() {
        let mut app = App::new();
        app.reconcile_sessions("  [0] session `1.0` (current)\n  [1] session `0.1` (background)");
        assert_eq!(app.sessions.len(), 2);
        assert_eq!(app.sessions[0].name, "1.0");
        assert!(app.sessions[0].current);
        assert_eq!(app.sessions[1].name, "0.1");
        assert!(!app.sessions[1].current);
    }

    #[test]
    fn reconcile_parses_main_console_session() {
        let mut app = App::new();
        app.reconcile_sessions("  [0] main console (no freq session)");
        assert_eq!(app.sessions.len(), 1);
        assert_eq!(app.sessions[0].name, "main console");
        assert!(!app.sessions[0].current);
    }

    #[test]
    fn reconcile_sessions_empty_text_keeps_snapshot() {
        let mut app = App::new();
        app.reconcile_sessions("  [0] session `1.0` (current)");
        app.reconcile_sessions("");
        assert_eq!(app.sessions.len(), 1);
    }

    #[test]
    fn reconcile_plugins_parses_name_and_namespace() {
        let mut app = App::new();
        app.reconcile_plugins("  cli-standard (command: std*)\n  extra (command: xns)");
        assert_eq!(app.plugins.len(), 2);
        assert_eq!(app.plugins[0].name, "cli-standard");
        assert_eq!(app.plugins[0].namespace, "std");
        assert!(app.plugins[0].active);
        assert_eq!(app.plugins[1].name, "extra");
        assert_eq!(app.plugins[1].namespace, "xns");
        assert!(!app.plugins[1].active);
    }

    #[test]
    fn section_header_text_keeps_glyph_for_cjk_title() {
        let open = section_header_text("会话", "#");
        assert!(open.contains('#'), "expanded glyph kept: {open:?}");
        assert!(display_width(&open) <= 24, "open row fits inner width: {open:?}");
        let closed = section_header_text("成员", ">");
        assert!(closed.contains('>'), "collapsed glyph kept: {closed:?}");
        assert!(display_width(&closed) <= 24, "closed row fits inner width: {closed:?}");
    }

    #[test]
    fn reconcile_plugins_normalizes_order_and_dedupes() {
        let mut app = App::new();
        // 输入顺序颠倒：归一化后按名排序，快照顺序稳定。
        app.reconcile_plugins("  extra (command: xns)\n  cli-standard (command: std)");
        assert_eq!(app.plugins[0].name, "cli-standard");
        assert_eq!(app.plugins[1].name, "extra");
        // 重复条目去重，不产生重复快照。
        app.reconcile_plugins(
            "  extra (command: xns)\n  extra (command: xns)\n  cli-standard (command: std)",
        );
        assert_eq!(app.plugins.len(), 2);
    }

    #[test]
    fn reconcile_plugins_empty_text_keeps_snapshot() {
        let mut app = App::new();
        app.reconcile_plugins("  cli-standard (command: std)");
        app.reconcile_plugins("");
        assert_eq!(app.plugins.len(), 1);
    }

    extern "C" fn stub_get_plugins_two(
        out: Out<'_, safer_ffi::vec::Vec<PluginMetadata>>,
    ) -> cli_core_types::Result {
        let mut a = PluginMetadata::default();
        a.name = "cli-standard".into();
        a.command_name = "std".into();
        let mut b = PluginMetadata::default();
        b.name = "extra".into();
        b.command_name = "xns".into();
        out.write(vec![a, b].into());
        cli_core_types::Result::success()
    }

    extern "C" fn stub_active_none(
        _name: &safer_ffi::String,
        out: Out<'_, i32>,
    ) -> cli_core_types::Result {
        out.write(0);
        cli_core_types::Result::success()
    }

    extern "C" fn stub_active_std(
        name: &safer_ffi::String,
        out: Out<'_, i32>,
    ) -> cli_core_types::Result {
        out.write(if name.to_string() == "cli-standard" { 1 } else { 0 });
        cli_core_types::Result::success()
    }

    #[test]
    fn reconcile_plugins_from_core_marks_active_state() {
        let mut app = App::new();
        app.get_all_plugins = Some(stub_get_plugins_two);
        app.is_namespace_active = Some(stub_active_std);
        app.reconcile_plugins_from_core();
        assert_eq!(app.plugins.len(), 2);
        let std = app.plugins.iter().find(|p| p.name == "cli-standard").unwrap();
        assert!(std.active);
        let xns = app.plugins.iter().find(|p| p.name == "extra").unwrap();
        assert!(!xns.active);
    }

    #[test]
    fn reconcile_plugins_from_core_clears_stale_star_after_detach() {
        let mut app = App::new();
        // 旧文本快照残留 `std*`；core 态已摘除（active=0）。
        app.reconcile_plugins("  cli-standard (command: std*)");
        app.get_all_plugins = Some(stub_get_plugins_two);
        app.is_namespace_active = Some(stub_active_none);
        app.reconcile_plugins_from_core();
        let std = app.plugins.iter().find(|p| p.name == "cli-standard").unwrap();
        assert!(!std.active, "stale star must be cleared from core active state");
    }

    #[test]
    fn append_entry_to_input_adds_space_separated_name() {
        let mut app = App::new();
        app.append_entry_to_input("alice");
        assert_eq!(app.input, "alice");
        app.append_entry_to_input("bob");
        assert_eq!(app.input, "alice bob");
        assert!(app.refocus_input);
    }

    #[test]
    fn append_entry_to_input_keeps_trailing_space() {
        let mut app = App::new();
        app.input = "kick ".to_string();
        app.append_entry_to_input("carol");
        assert_eq!(app.input, "kick carol");
    }

    #[test]
    fn chat_scroll_clamps_at_zero() {
        let mut app = App::new();
        app.scroll_up(5);
        assert!(!app.follow);
        assert_eq!(app.scroll_y, 5);
        app.scroll_down(2);
        assert_eq!(app.scroll_y, 3);
        app.scroll_down(10);
        assert_eq!(app.scroll_y, 0);
        assert!(app.follow);
    }

    #[test]
    fn chat_offset_follows_bottom_then_backtracks() {
        // 20 行、视口 8：贴底偏移 = 12。
        assert_eq!(chat_offset(20, 8, true, 0), 12);
        // 回看 3 行：偏移从底部向顶部回退到 9。
        assert_eq!(chat_offset(20, 8, false, 3), 9);
        // 回看超过历史：钳制到顶部 0。
        assert_eq!(chat_offset(20, 8, false, 20), 0);
        // 日志不足一屏：始终在顶部。
        assert_eq!(chat_offset(3, 8, true, 0), 0);
        assert_eq!(chat_offset(3, 8, false, 5), 0);
        // 空日志：不产生负偏移。
        assert_eq!(chat_offset(0, 8, false, 5), 0);
    }

    #[test]
    fn chat_offset_backtrack_decreases_not_increases() {
        // 回归：回看历史必须减小偏移（向顶部回退），而不是从底部继续增大。
        let bottom = chat_offset(20, 8, true, 0);
        let reviewed = chat_offset(20, 8, false, 4);
        assert!(reviewed < bottom);
        assert_eq!(reviewed, bottom - 4);
    }

    #[test]
    fn completes_command_prefix() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_COMMANDS.lock().unwrap() =
            vec!["connect".to_string(), "status".to_string(), "unload".to_string()];
        app.input = "con".into();
        app.refresh_completions();
        assert!(app.completions.iter().any(|c| c == "connect"));
    }

    #[test]
    fn completes_member_prefix_after_command() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_ARG_SPEC.lock().unwrap() = vec![("msg".to_string(), 1, 1, String::new())];
        app.members = vec!["alice".to_string().into(), "bob".to_string().into()];
        app.input = "msg al".into();
        app.refresh_completions();
        assert_eq!(app.completions, vec!["alice".to_string()]);
    }

    #[test]
    fn completes_plugin_name_after_plugin_load_or_unload() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_ARG_SPEC.lock().unwrap() = vec![
            ("plugin load".to_string(), 1, 6, String::new()),
            ("plugin unload".to_string(), 1, 6, String::new()),
        ];
        app.plugins = vec![
            PluginEntry {
                name: "cli-standard".to_string().into(),
                namespace: "std".to_string().into(),
                active: true,
            },
            PluginEntry {
                name: "extra".to_string().into(),
                namespace: "xns".to_string().into(),
                active: false,
            },
        ];
        app.input = "plugin load cl".into();
        app.refresh_completions();
        assert_eq!(app.completions, vec!["cli-standard".to_string()]);

        app.input = "plugin unload ex".into();
        app.refresh_completions();
        assert_eq!(app.completions, vec!["extra".to_string()]);
    }

    #[test]
    fn completes_namespace_after_namespace_load_or_unload() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_ARG_SPEC.lock().unwrap() = vec![
            ("namespace load".to_string(), 1, 7, String::new()),
            ("namespace unload".to_string(), 1, 7, String::new()),
        ];
        app.plugins = vec![
            PluginEntry {
                name: "cli-standard".to_string().into(),
                namespace: "std".to_string().into(),
                active: true,
            },
            PluginEntry {
                name: "extra".to_string().into(),
                namespace: "xns".to_string().into(),
                active: false,
            },
        ];
        app.input = "namespace load x".into();
        app.refresh_completions();
        assert_eq!(app.completions, vec!["xns".to_string()]);

        app.input = "namespace unload st".into();
        app.refresh_completions();
        assert_eq!(app.completions, vec!["std".to_string()]);
    }

    #[test]
    fn arg_spec_routes_to_plugin_namespace_member_option() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_ARG_SPEC.lock().unwrap() = vec![
            ("plugin load".to_string(), 1, 6, String::new()),
            ("namespace load".to_string(), 1, 7, String::new()),
            ("msg".to_string(), 1, 1, String::new()),
            ("set".to_string(), 1, 4, String::new()),
            ("set".to_string(), 2, 8, String::new()),
        ];
        let mut kind_of = |input: &str| {
            app.input = input.into();
            app.completion_context().kind
        };
        assert_eq!(kind_of("plugin load x"), FieldKind::Plugin);
        assert_eq!(kind_of("namespace load x"), FieldKind::Namespace);
        assert_eq!(kind_of("msg a"), FieldKind::Member);
        assert_eq!(kind_of("set pre"), FieldKind::OptionKey);
        assert_eq!(kind_of("set k v"), FieldKind::NoCompletion);
    }

    #[test]
    fn empty_prompt_shows_no_completions() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);

        app.input = "con".into();
        app.refresh_completions();
        assert!(!app.completions.is_empty(), "prefix still completes");

        // 提交后输入被清空：浮层必须随之消失，否则会一直盖在聊天区上。
        app.input.clear();
        app.refresh_completions();
        assert!(
            app.completions.is_empty(),
            "empty prompt must not list every command: {:?}",
            app.completions
        );

        // 纯空白同样不产生候选。
        app.input = "   ".into();
        app.refresh_completions();
        assert!(app.completions.is_empty());
    }

    #[test]
    fn no_command_names_after_command_without_arg_source() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        // 参数规格桩表为空：未命中位置落 NO_COMPLETION，不回退命令名候选。
        app.input = "status ".into();
        app.refresh_completions();
        assert!(
            app.completions.is_empty(),
            "no command names after a no-arg command: {:?}",
            app.completions
        );

        app.input = "route ".into();
        app.refresh_completions();
        assert!(app.completions.is_empty());
    }

    #[test]
    fn command_name_completion_only_at_first_word() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_COMMANDS.lock().unwrap() =
            vec!["connect".to_string(), "status".to_string(), "unload".to_string()];
        app.input = "sta".into();
        app.refresh_completions();
        assert!(app.completions.iter().any(|c| c == "status"));
    }

    #[test]
    fn unload_is_in_first_word_command_completion() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_COMMANDS.lock().unwrap() =
            vec!["connect".to_string(), "status".to_string(), "unload".to_string()];
        app.input = "un".into();
        app.refresh_completions();
        assert!(app.completions.iter().any(|c| c == "unload"));
    }

    #[test]
    fn completes_registered_option_prefix_case_insensitive() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_ARG_SPEC.lock().unwrap() = vec![("set".to_string(), 1, 4, String::new())];
        app.registered_options = vec![
            "SERVER".to_string().into(),
            "PORT".to_string().into(),
            "PREFER_COMMAND_LINE".to_string().into(),
        ];
        app.input = "set pre".into();
        app.refresh_completions();
        assert_eq!(app.completions, vec!["PREFER_COMMAND_LINE".to_string()]);
    }

    #[test]
    fn completes_option_value_for_registered_key() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        app.get_option_values = Some(STUB_OPTION_VALUES);
        *STUB_OPTION_VALUE_ROWS.lock().unwrap() = vec![
            (
                "LANGUAGE".into(),
                vec!["en-us".into(), "zh-cn".into(), "zh-tw".into(), "ja-jp".into()],
            ),
            ("PREFER_COMMAND_LINE".into(), vec!["yes".into(), "no".into()]),
        ];
        app.registered_options = vec!["LANGUAGE".into(), "PREFER_COMMAND_LINE".into()];
        app.input = "setg LANGUAGE zh".into();
        assert_eq!(app.completion_context().kind, FieldKind::OptionValue);
        app.refresh_completions();
        assert_eq!(app.completions, vec!["zh-cn".to_string(), "zh-tw".to_string()]);
    }

    #[test]
    fn completion_view_shows_all_when_fewer_than_view() {
        let mut app = App::new();
        app.completions =
            vec!["a".to_string().into(), "b".to_string().into(), "c".to_string().into()];
        app.clamp_completion_scroll();
        assert_eq!(app.comp_scroll, 0);
    }

    #[test]
    fn completion_arrows_activate_first_down_and_last_up() {
        let mut app = App::new();
        app.completions = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        // Inactive list: first Down selects the first candidate, not the second.
        app.cycle_completion(1);
        assert!(app.completion_active);
        assert_eq!(app.comp_idx, 0);
        app.cycle_completion(1);
        assert_eq!(app.comp_idx, 1);
        app.cycle_completion(-1);
        assert_eq!(app.comp_idx, 0);
        // Inactive list: first Up selects the last candidate.
        app.completion_active = false;
        app.cycle_completion(-1);
        assert!(app.completion_active);
        assert_eq!(app.comp_idx, 2);
        // Active list wraps in both directions.
        app.cycle_completion(1);
        assert_eq!(app.comp_idx, 0);
        app.cycle_completion(-1);
        assert_eq!(app.comp_idx, 2);
    }

    #[test]
    fn completion_window_follows_highlight_down() {
        let mut app = App::new();
        app.completions = (0..8).map(|i| format!("c{i}")).collect();
        app.completion_active = true;
        // 下移到第 6 项（idx 5），窗口平移到 1。
        for _ in 0..5 {
            app.cycle_completion(1);
        }
        assert_eq!(app.comp_idx, 5);
        assert_eq!(app.comp_scroll, 1);
        // 到最后一项 idx 7，窗口钳到 last = 8 - 5 = 3。
        for _ in 0..2 {
            app.cycle_completion(1);
        }
        assert_eq!(app.comp_idx, 7);
        assert_eq!(app.comp_scroll, 3);
    }

    #[test]
    fn completion_window_follows_highlight_up() {
        let mut app = App::new();
        app.completions = (0..8).map(|i| format!("c{i}")).collect();
        app.completion_active = true;
        app.comp_idx = 7;
        app.comp_scroll = 3;
        // 上移到 idx 2：高亮落出窗口顶部，窗口回卷到 2。
        for _ in 0..5 {
            app.cycle_completion(-1);
        }
        assert_eq!(app.comp_idx, 2);
        assert_eq!(app.comp_scroll, 2);
        // 继续上移到 idx 0，窗口贴顶 0。
        for _ in 0..2 {
            app.cycle_completion(-1);
        }
        assert_eq!(app.comp_idx, 0);
        assert_eq!(app.comp_scroll, 0);
    }

    #[test]
    fn accept_completion_fills_first_token() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_COMMANDS.lock().unwrap() = vec!["connect".to_string()];
        app.input = "con".into();
        app.refresh_completions();
        let first = app.completions[0].clone();
        app.accept_completion();
        // 主命令行接受首词候选后补空格，进入第一参数位置。
        assert_eq!(app.input, format!("{first} "));
    }

    #[test]
    fn slash_prefix_completes_commands_and_keeps_the_slash() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_COMMANDS.lock().unwrap() = vec!["connect".to_string(), "copyright".to_string()];
        app.input = "/con".into();
        app.refresh_completions();
        assert_eq!(app.completions, vec!["connect".to_string()]);
        app.accept_completion();
        assert_eq!(app.input, "/connect ");
    }

    #[test]
    fn slash_prefix_completes_subcommands_after_trailing_space() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_SUBS.lock().unwrap() =
            vec![("workspace".to_string(), vec!["list".to_string(), "new".to_string()])];
        app.input = "/workspace ".into();
        app.refresh_completions();
        assert_eq!(app.completions, vec!["list".to_string(), "new".to_string()]);
        app.accept_completion();
        assert_eq!(app.input, "/workspace list ");
    }

    #[test]
    fn nested_subcommand_paths_complete_for_ui_component() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_SUBS.lock().unwrap() = vec![(
            "ui component".to_string(),
            vec!["add".to_string(), "remove".to_string()],
        )];
        app.input = "/ui component ".into();
        app.refresh_completions();
        assert_eq!(app.completions, vec!["add".to_string(), "remove".to_string()]);
        app.input = "/ui component a".into();
        app.refresh_completions();
        assert_eq!(app.completions, vec!["add".to_string()]);
        app.accept_completion();
        assert_eq!(app.input, "/ui component add ");
    }

    #[test]
    fn completes_subcommand_after_compound_prefix() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_SUBS.lock().unwrap() =
            vec![("workspace".to_string(), vec!["list".to_string(), "new".to_string()])];
        app.members = vec!["alice".to_string().into()];
        app.input = "workspace l".into();
        app.refresh_completions();
        assert!(app.completions.iter().any(|c| c == "list"));
        // 第二词位置不应回退到成员名补全。
        assert!(!app.completions.iter().any(|c| c == "alice"));
    }

    #[test]
    fn completes_all_subcommands_after_trailing_space() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_SUBS.lock().unwrap() =
            vec![("show".to_string(), vec!["active_users".to_string(), "options".to_string()])];
        app.input = "show ".into();
        app.refresh_completions();
        assert!(app.completions.iter().any(|c| c == "active_users"));
        assert!(app.completions.iter().any(|c| c == "options"));
        assert_eq!(app.completions, vec!["active_users".to_string(), "options".to_string()]);
    }

    #[test]
    fn accept_subcommand_advances_past_separator() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_SUBS.lock().unwrap() =
            vec![("workspace".to_string(), vec!["list".to_string(), "new".to_string()])];
        app.input = "workspace ".into();
        app.refresh_completions();
        let sub = app.completions[0].clone();
        app.accept_completion();
        // 接受子命令后保留分隔空格，光标进入子命令之后的参数位置。
        assert_eq!(app.input, format!("workspace {sub} "));
    }

    #[test]
    fn history_prev_recalls_older_commands() {
        let mut app = App::new();
        app.history = vec!["connect".to_string().into(), "msg hi".to_string().into()];
        app.history_prev();
        assert_eq!(app.input, "msg hi");
        app.history_prev();
        assert_eq!(app.input, "connect");
    }

    #[test]
    fn history_next_returns_to_empty_input() {
        let mut app = App::new();
        app.history = vec!["connect".to_string().into(), "msg hi".to_string().into()];
        app.history_idx = Some(0);
        app.history_next();
        assert_eq!(app.input, "msg hi");
        app.history_next();
        assert!(app.input.is_empty());
        assert_eq!(app.history_idx, None);
    }

    #[test]
    fn history_command_lists_past_commands() {
        let path = temp_history("list");
        let mut app = App::new();
        app.naked_commands = true;
        app.history_path = Some(path.clone());
        app.input = "connect".into();
        submit(&mut app, &STUB_RUN, &STUB_DRAIN);
        app.input = "history".into();
        submit(&mut app, &STUB_RUN, &STUB_DRAIN);
        let Some(Dialog::Info { lines, .. }) = &app.dialog else {
            panic!("expected the history dialog");
        };
        // Only real commands are listed: the builtin does not record itself.
        assert!(lines.iter().any(|l| l.contains("connect")), "{lines:?}");
        assert!(!lines.iter().any(|l| l.contains("history")), "{lines:?}");
        assert_eq!(crate::history::load(&path), vec!["connect"]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn history_clear_forgets_memory_and_file() {
        let path = temp_history("clear");
        let mut app = App::new();
        app.naked_commands = true;
        app.history_path = Some(path.clone());
        app.input = "connect".into();
        submit(&mut app, &STUB_RUN, &STUB_DRAIN);
        assert!(!crate::history::load(&path).is_empty());
        app.input = "history clear".into();
        submit(&mut app, &STUB_RUN, &STUB_DRAIN);
        assert!(app.history.is_empty());
        assert!(app.history_idx.is_none());
        assert!(!path.exists());
        assert!(app.log.iter().any(|l| l.text == crate::tr("history.cleared")));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn history_command_reports_an_empty_file() {
        let path = temp_history("empty");
        let mut app = App::new();
        app.naked_commands = true;
        app.history_path = Some(path.clone());
        app.input = "history".into();
        submit(&mut app, &STUB_RUN, &STUB_DRAIN);
        assert!(app.dialog.is_none());
        assert!(app.log.iter().any(|l| l.text == crate::tr("history.empty")));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn history_tail_and_search_filter_the_listing() {
        let path = temp_history("filter");
        let mut app = App::new();
        app.naked_commands = true;
        app.history_path = Some(path.clone());
        for cmd in ["connect", "msg hello", "ls", "msg hi"] {
            app.input = cmd.into();
            submit(&mut app, &STUB_RUN, &STUB_DRAIN);
            app.dialog = None;
        }
        // history <N>: only the newest N entries, numbered by their real position.
        app.input = "history 2".into();
        submit(&mut app, &STUB_RUN, &STUB_DRAIN);
        let Some(Dialog::Info { lines, .. }) = &app.dialog else {
            panic!("expected the history dialog");
        };
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].contains("ls") && lines[1].contains("msg hi"), "{lines:?}");
        app.dialog = None;
        // history search <keyword>: case-insensitive substring over the whole list.
        app.input = "history search MSG".into();
        submit(&mut app, &STUB_RUN, &STUB_DRAIN);
        let Some(Dialog::Info { lines, .. }) = &app.dialog else {
            panic!("expected the history dialog");
        };
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines.iter().all(|l| l.contains("msg")), "{lines:?}");
        app.dialog = None;
        // No match is a plain message, not an empty dialog.
        app.input = "history search nope".into();
        submit(&mut app, &STUB_RUN, &STUB_DRAIN);
        assert!(app.dialog.is_none());
        assert!(app.log.iter().any(|l| l.text == crate::tr("history.no_match")));
        // An unknown argument prints the usage line.
        app.input = "history nope".into();
        submit(&mut app, &STUB_RUN, &STUB_DRAIN);
        assert!(app.dialog.is_none());
        assert!(app.log.iter().any(|l| l.text == crate::tr("history.usage")));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn history_file_option_redirects_the_live_history() {
        use std::sync::Mutex;
        static FILES: Mutex<Option<String>> = Mutex::new(None);
        unsafe extern "C" fn option_for(
            key: &safer_ffi::String,
            out: Out<'_, TaggedOption<safer_ffi::String>>,
        ) -> cli_core_types::Result {
            let key = key.to_string();
            let val = if key == "HISTORY_FILE" { FILES.lock().unwrap().clone() } else { None };
            out.write(val.map(|v| v.into()).into());
            cli_core_types::Result::success()
        }
        let dir = std::env::temp_dir().join(format!("tc-history-opt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let custom = dir.join("custom.hist");
        std::fs::write(&custom, "from_file\n").unwrap();
        *FILES.lock().unwrap() = Some(custom.to_string_lossy().into_owned());

        let mut app = App::new();
        app.naked_commands = true;
        app.history = vec!["stale".to_string().into()];
        app.history_path = Some(dir.join("old.hist"));
        app.get_option = Some(option_for);

        // `history` follows the option: it reloads from the new file.
        app.input = "history".into();
        submit(&mut app, &STUB_RUN, &STUB_DRAIN);
        let Some(Dialog::Info { lines, .. }) = &app.dialog else {
            panic!("expected the history dialog");
        };
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("from_file"), "{lines:?}");
        app.dialog = None;

        // Submitted commands are appended to the new file, not the old one.
        app.input = "connect".into();
        submit(&mut app, &STUB_RUN, &STUB_DRAIN);
        assert_eq!(crate::history::load(&custom), vec!["from_file", "connect"]);
        assert!(!dir.join("old.hist").exists());

        *FILES.lock().unwrap() = None;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_ring_stays_capped() {
        let mut app = App::new();
        for i in 0..(crate::history::MAX_ENTRIES + 5) {
            app.input = format!("cmd {i}");
            submit(&mut app, &STUB_RUN, &STUB_DRAIN);
        }
        // The in-memory ring mirrors the file depth: the oldest are dropped.
        assert_eq!(app.history.len(), crate::history::MAX_ENTRIES);
        assert_eq!(app.history.first().map(String::as_str), Some("cmd 5"));
        assert_eq!(app.history.last().map(String::as_str), Some("cmd 504"));
    }

    /// A throw-away history file next to the other test state.
    fn temp_history(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("tc-hist-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir.join(crate::history::FILE_NAME)
    }

    #[test]
    fn arrow_keys_split_completion_from_history() {
        // Up/Down drive the completion list; Shift+Up/Down drive history.
        assert_eq!(resolve_input_action(vk::UP, true), InputAction::CompletionPrev);
        assert_eq!(resolve_input_action(vk::DOWN, true), InputAction::CompletionNext);
        assert_eq!(resolve_input_action(kbmod::SHIFT | vk::UP, true), InputAction::HistoryPrev);
        assert_eq!(resolve_input_action(kbmod::SHIFT | vk::DOWN, true), InputAction::HistoryNext);
        // No completions: plain Up/Down resolve to None, they do not fall back
        // to walking history.
        assert_eq!(resolve_input_action(vk::UP, false), InputAction::None);
        assert_eq!(resolve_input_action(vk::DOWN, false), InputAction::None);
        assert_eq!(resolve_input_action(kbmod::SHIFT | vk::UP, false), InputAction::HistoryPrev);
        assert_eq!(resolve_input_action(vk::TAB, true), InputAction::None);
    }

