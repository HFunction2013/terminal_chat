    #[test]
    fn completion_highlight_preserved_when_candidates_unchanged() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_ARG_SPEC.lock().unwrap() = vec![("msg".to_string(), 1, 1, String::new())];
        app.members = vec![
            "alice".to_string().into(),
            "andrew".to_string().into(),
            "anna".to_string().into(),
        ];
        app.input = "msg a".into();
        app.refresh_completions();
        assert!(app.completions.len() > 1);
        app.cycle_completion(1);
        let idx = app.comp_idx;
        let scroll = app.comp_scroll;
        // 重绘帧候选未变：高亮与视口保留，不被刷回顶部。
        app.refresh_completions();
        assert_eq!(app.comp_idx, idx);
        assert_eq!(app.comp_scroll, scroll);
    }

    #[test]
    fn completion_view_resets_when_candidates_change() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_ARG_SPEC.lock().unwrap() = vec![("msg".to_string(), 1, 1, String::new())];
        app.members = vec![
            "alice".to_string().into(),
            "andrew".to_string().into(),
            "anna".to_string().into(),
        ];
        app.input = "msg a".into();
        app.refresh_completions();
        app.cycle_completion(1);
        app.completion_active = true;
        // 前缀改变 -> 候选集合变化，回到首项并退出选择态。
        app.input = "msg z".into();
        app.refresh_completions();
        assert_eq!(app.comp_idx, 0);
        assert_eq!(app.comp_scroll, 0);
        assert!(!app.completion_active);
    }

    #[test]
    fn builtin_exit_sets_flag() {
        let mut app = App::new();
        assert!(try_builtin(&mut app, &["exit".to_string()]));
        assert!(app.exit);
        assert!(try_builtin(&mut app, &["q".to_string()]));
        assert!(app.exit);
    }

    #[test]
    fn background_refresh_stays_silent_but_typed_command_echoes() {
        let mut app = App::new();
        let refresh = [
            vec!["show".to_string(), "active_users".to_string()],
            vec!["show".to_string(), "plugins".to_string()],
            vec!["plugin".to_string(), "list".to_string()],
            vec!["sessions".to_string(), "list".to_string()],
        ];
        // 后台自动投递：静默，不写输出区。
        let before = app.log.len();
        for argv in &refresh {
            run_argv(&mut app, &STUB_RUN, &STUB_DRAIN, argv, true, false);
        }
        assert_eq!(app.log.len(), before, "background refreshes must stay out of the output log");

        // 用户主动敲入同一条命令：正常回显命令行到输出区。
        for argv in &refresh {
            run_argv(&mut app, &STUB_RUN, &STUB_DRAIN, argv, false, false);
        }
        assert!(
            app.log.iter().any(|l| l.text.starts_with("tc> plugin list")),
            "a typed refresh command must echo its command line"
        );
    }

    #[test]
    fn builtin_clear_empties_log() {
        let mut app = App::new();
        app.push_line("x".to_string(), LineKind::System);
        assert!(try_builtin(&mut app, &["clear".to_string()]));
        assert!(app.log.is_empty());
    }

    #[test]
    fn builtin_version_opens_info_dialog() {
        let mut app = App::new();
        let before = app.log.len();
        assert!(try_builtin(&mut app, &["version".to_string()]));
        assert!(matches!(app.dialog, Some(Dialog::Info { .. })));
        assert_eq!(app.log.len(), before);
    }

    #[test]
    fn unknown_command_is_not_builtin() {
        let mut app = App::new();
        assert!(!try_builtin(&mut app, &["msg".to_string(), "hi".to_string()]));
    }

    #[test]
    fn builtin_help_opens_modal_not_log() {
        let mut app = App::new();
        let before = app.log.len();
        assert!(try_builtin(&mut app, &["help".to_string()]));
        match &app.dialog {
            Some(Dialog::Info { title, lines }) => {
                assert_eq!(title, "Help");
                assert!(!lines.is_empty());
            }
            _ => panic!("expected Info dialog"),
        }
        assert_eq!(app.log.len(), before);
        assert!(!app.log.iter().any(|l| l.text.contains("Built-in:")));
    }

    #[test]
    fn builtin_license_opens_plain_dialog() {
        let mut app = App::new();
        assert!(try_builtin(&mut app, &["license".to_string()]));
        match &app.dialog {
            Some(Dialog::Info { title, lines }) => {
                assert_eq!(title, "License");
                assert!(!lines.is_empty());
            }
            _ => panic!("expected Info dialog"),
        }
    }

    #[test]
    fn builtin_about_copyright_open_dialogs() {
        let mut app = App::new();
        assert!(try_builtin(&mut app, &["about".to_string()]));
        let title = match &app.dialog {
            Some(Dialog::Info { title, .. }) => title.as_str(),
            _ => "",
        };
        assert_eq!(title, "About");
        assert!(try_builtin(&mut app, &["copyright".to_string()]));
        let title = match &app.dialog {
            Some(Dialog::Info { title, .. }) => title.as_str(),
            _ => "",
        };
        assert_eq!(title, "Copyright");
    }

    #[test]
    fn copyright_text_names_hfunction_author() {
        let text = crate::copyright_text();
        assert!(text.contains("HFunction2013"), "{text}");
        assert!(!text.contains("HZFY"), "{text}");
    }

    #[cfg(debug_assertions)]
    #[test]
    fn nickname_is_hf_two_lowercase_letters() {
        for _ in 0..20 {
            let nick = random_nickname();
            assert!(nick.starts_with("hf"));
            assert_eq!(nick.len(), 4);
            assert!(nick[2..].chars().all(|c| c.is_ascii_lowercase()));
        }
    }

    #[test]
    fn seed_argv_seeds_defaults_when_empty() {
        let cmds = seed_argv("", "");
        assert_eq!(
            cmds[0],
            vec!["setg".to_string(), "SERVER".to_string(), "127.0.0.1".to_string()]
        );
        assert_eq!(cmds[1], vec!["setg".to_string(), "PORT".to_string(), "50051".to_string()]);
        assert_eq!(cmds[2][0], "setg");
        assert_eq!(cmds[2][1], "USERNAME");
        assert!(cmds[2][2].starts_with("hf") && cmds[2][2].len() == 4);
        assert_eq!(cmds.last().unwrap(), &vec!["connect".to_string()]);
    }

    #[test]
    fn seed_argv_keeps_explicit_config() {
        let cmds = seed_argv("10.0.0.2", "alice");
        assert!(cmds.iter().all(|c| c[0] != "setg"));
        assert_eq!(cmds, vec![vec!["connect".to_string()]]);
    }

    #[test]
    fn repl_only_commands_are_intercepted_in_tui() {
        for cmd in ["banner", "train", "sleep"] {
            let mut app = App::new();
            assert!(try_builtin(&mut app, &[cmd.to_string()]), "{cmd} should be intercepted");
            assert!(app.log.iter().any(|l| l.text.contains("REPL")), "{cmd} should hint REPL");
        }
        // 编辑器经后台 worker 拉起，前后由终端钩子切换全屏，不在本地拦截。
        let mut app = App::new();
        assert!(!try_builtin(&mut app, &["editor".to_string()]));
    }

    #[test]
    fn truthy_recognizes_on_true_1_yes() {
        for v in ["on", "true", "1", "yes", "ON", "Yes", "True", " y ", "enabled", "enable", "y"] {
            assert!(is_truthy(v), "{v} should be truthy");
        }
        for v in ["", "off", "0", "no", "false", "n", "yep"] {
            assert!(!is_truthy(v), "{v} should be falsy");
        }
    }

    #[test]
    fn form_argv_join_omits_empty_password() {
        let spec = stub_spec("join_freq", "", vec![]);
        let with_pw = form_argv(&spec, &["abc".into(), "secret".into()]);
        assert_eq!(with_pw, vec!["join_freq".to_string(), "abc".to_string(), "secret".to_string()]);

        let no_pw = form_argv(&spec, &["abc".into(), "".into()]);
        assert_eq!(no_pw, vec!["join_freq".to_string(), "abc".to_string()]);
    }

    #[test]
    fn form_argv_create_freq_omits_empty_password() {
        let spec = stub_spec("create_freq", "", vec![]);
        let with_pw = form_argv(&spec, &["abc".into(), "secret".into()]);
        assert_eq!(
            with_pw,
            vec!["create_freq".to_string(), "abc".to_string(), "secret".to_string()]
        );

        let no_pw = form_argv(&spec, &["abc".into(), "".into()]);
        assert_eq!(no_pw, vec!["create_freq".to_string(), "abc".to_string()]);
    }

    #[test]
    fn open_form_initializes_focus_and_values() {
        let mut app = App::new();
        let spec =
            stub_spec("join_freq", "", vec![stub_field(true, false), stub_field(false, true)]);
        app.open_form(&spec);
        let Some(Dialog::Form(form)) = &app.dialog else {
            panic!("expected form dialog");
        };
        assert_eq!(form.focus, 0);
        assert_eq!(form.values.len(), spec.fields.len());
        assert!(app.dialog_buffer().unwrap().is_empty());
    }

    #[test]
    fn form_required_field_blocks_advance() {
        let mut app = App::new();
        let spec =
            stub_spec("join_freq", "", vec![stub_field(true, false), stub_field(false, true)]);
        app.open_form(&spec);
        // 必填的 freq 留空：回车应停留在第一字段。
        dialog_advance(&mut app, &STUB_RUN, &STUB_DRAIN);
        let Dialog::Form(form) = app.dialog.as_ref().unwrap() else {
            panic!("expected form dialog");
        };
        assert_eq!(form.focus, 0);

        // 填入 freq 后推进到可选密码字段。
        app.dialog_buffer().unwrap().push_str("abc");
        dialog_advance(&mut app, &STUB_RUN, &STUB_DRAIN);
        let Dialog::Form(form) = app.dialog.as_ref().unwrap() else {
            panic!("expected form dialog");
        };
        assert_eq!(form.focus, 1);
    }

    #[test]
    fn form_action_prefills_when_prefer_cli() {
        let spec = stub_spec("join_freq", "join_freq ", vec![]);
        // 命令行偏好：退回输入框预填，不弹窗、不执行。
        let before = RUN_CALLS.load(std::sync::atomic::Ordering::SeqCst);
        let mut app = App::new();
        app.prefer_cli = true;
        app.is_connected = Some(STUB_CONNECTED);
        run_action(&mut app, &STUB_RUN, &STUB_DRAIN, &Action::Form(Box::new(spec.clone())));
        assert_eq!(app.input, spec.prefill.as_str());
        assert!(app.dialog.is_none());
        // 预填路径绝不触发命令执行。
        assert_eq!(RUN_CALLS.load(std::sync::atomic::Ordering::SeqCst), before);

        // 默认：弹出表单收集参数，同样不在菜单点击时直接执行。
        let before2 = RUN_CALLS.load(std::sync::atomic::Ordering::SeqCst);
        let mut app = App::new();
        app.is_connected = Some(STUB_CONNECTED);
        run_action(&mut app, &STUB_RUN, &STUB_DRAIN, &Action::Form(Box::new(spec.clone())));
        assert!(app.dialog.is_some());
        assert!(app.input.is_empty());
        assert_eq!(RUN_CALLS.load(std::sync::atomic::Ordering::SeqCst), before2);
    }

    #[test]
    fn registry_form_spec_matches_single_and_compound_commands() {
        *STUB_FORM_CMDS.lock().unwrap() =
            vec!["upload".to_string(), "workspace switch".to_string()];

        let upload = vec!["upload".to_string()];
        assert_eq!(registry_form_spec(&upload, Some(&STUB_FORM_SPEC)).unwrap().cmd, "upload");

        let switch_ws = vec!["workspace".to_string(), "switch".to_string()];
        assert_eq!(
            registry_form_spec(&switch_ws, Some(&STUB_FORM_SPEC)).unwrap().cmd,
            "workspace switch"
        );

        // 只有复合命令的首 token 时不应误匹配。
        let ws_only = vec!["workspace".to_string()];
        assert!(registry_form_spec(&ws_only, Some(&STUB_FORM_SPEC)).is_none());

        let bogus = vec!["definitely_not_a_command".to_string()];
        assert!(registry_form_spec(&bogus, Some(&STUB_FORM_SPEC)).is_none());
    }

    #[test]
    fn missing_arg_command_opens_form_when_not_prefer_cli() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        *STUB_FORM_CMDS.lock().unwrap() = vec!["upload".to_string()];
        let mut app = App::new();
        app.is_connected = Some(STUB_CONNECTED);
        app.get_form_spec = Some(STUB_FORM_SPEC);
        let before = RUN_CALLS.load(std::sync::atomic::Ordering::SeqCst);

        // 缺参、非命令行偏好：打开 upload 表单，不进 FFI。
        execute_or_dialog(&mut app, &STUB_RUN, &STUB_DRAIN, &["upload".to_string()]);
        let Some(Dialog::Form(form)) = &app.dialog else {
            panic!("expected form dialog");
        };
        assert_eq!(form.spec.cmd.as_str(), "upload");
        assert_eq!(RUN_CALLS.load(std::sync::atomic::Ordering::SeqCst), before);
    }

    #[test]
    fn missing_arg_command_skips_form_when_prefer_cli() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        app.is_connected = Some(STUB_CONNECTED);
        app.prefer_cli = true;
        let before = RUN_CALLS.load(std::sync::atomic::Ordering::SeqCst);

        // 命令行偏好：缺参也不弹窗，直接交命令行/FFI。
        execute_or_dialog(&mut app, &STUB_RUN, &STUB_DRAIN, &["upload".to_string()]);
        assert!(app.dialog.is_none());
        assert_eq!(RUN_CALLS.load(std::sync::atomic::Ordering::SeqCst), before + 1);
    }

    #[test]
    fn info_command_prints_to_log_when_prefer_cli_and_pops_dialog_otherwise() {
        // 命令行偏好：help/license 等信息命令直接落输出区，不弹 Info 窗。
        let mut app = App::new();
        app.prefer_cli = true;
        assert!(try_builtin(&mut app, &["help".to_string()]));
        assert!(app.dialog.is_none());
        assert!(app.log.iter().any(|l| l.text == "Help"));
        assert!(app.log.iter().any(|l| l.text.contains("Built-in:")));

        // 默认偏好：弹出 Info 窗。
        let mut app = App::new();
        assert!(try_builtin(&mut app, &["help".to_string()]));
        assert!(matches!(app.dialog, Some(Dialog::Info { .. })));
    }

    #[test]
    fn command_with_args_does_not_open_form() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        app.is_connected = Some(STUB_CONNECTED);
        let before = RUN_CALLS.load(std::sync::atomic::Ordering::SeqCst);

        execute_or_dialog(
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &["upload".to_string(), ".gitignore".to_string()],
        );
        assert!(app.dialog.is_none());
        assert_eq!(RUN_CALLS.load(std::sync::atomic::Ordering::SeqCst), before + 1);
    }

    #[test]
    fn form_action_blocked_when_not_connected() {
        // 未连接：云端命令不弹表单、不预填，只留提示。
        let mut app = App::new();
        run_action(
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &Action::Form(Box::new(stub_spec("join_freq", "", vec![]))),
        );
        assert!(app.dialog.is_none());
        assert!(app.input.is_empty());
    }

    #[test]
    fn bare_input_is_a_literal_message_when_naked_commands_are_off() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        RAN_ARGV.lock().unwrap().clear();
        let mut app = App::new();
        app.is_connected = Some(STUB_CONNECTED);

        // Default (off): bare input goes out as a message to the whole frequency.
        app.input = "hello world".into();
        submit(&mut app, &RECORD_RUN, &STUB_DRAIN);
        // A leading slash always marks a command.
        app.input = "/reply hi".into();
        submit(&mut app, &RECORD_RUN, &STUB_DRAIN);
        // A leading dash is a literal message escape when naked commands are off.
        app.input = "-reply hi".into();
        submit(&mut app, &RECORD_RUN, &STUB_DRAIN);
        let ran = RAN_ARGV.lock().unwrap().clone();
        assert_eq!(
            ran,
            vec![
                vec!["msg".to_string(), "hello world".to_string()],
                vec!["reply".to_string(), "hi".to_string()],
                vec!["msg".to_string(), "-reply hi".to_string()],
            ]
        );
    }

    #[test]
    fn bare_input_is_a_command_when_naked_commands_are_on() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        RAN_ARGV.lock().unwrap().clear();
        let mut app = App::new();
        app.is_connected = Some(STUB_CONNECTED);
        app.naked_commands = true;

        app.input = "reply hi".into();
        submit(&mut app, &RECORD_RUN, &STUB_DRAIN);
        app.input = "/reply there".into();
        submit(&mut app, &RECORD_RUN, &STUB_DRAIN);
        app.input = "-hello world".into();
        submit(&mut app, &RECORD_RUN, &STUB_DRAIN);
        let ran = RAN_ARGV.lock().unwrap().clone();
        assert_eq!(
            ran,
            vec![
                vec!["reply".to_string(), "hi".to_string()],
                vec!["reply".to_string(), "there".to_string()],
                vec!["msg".to_string(), "hello world".to_string()],
            ]
        );
    }

    #[test]
    fn inline_option_prefix_keeps_builtin_detection() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        app.naked_commands = true;
        app.input = "EDITOR=notepad exit".into();
        submit(&mut app, &STUB_RUN, &STUB_DRAIN);
        assert!(app.exit, "inline option prefix still resolves `exit`");
    }

    #[test]
    fn inline_option_prefix_still_opens_registered_form() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        *STUB_FORM_CMDS.lock().unwrap() = vec!["upload".to_string()];
        let mut app = App::new();
        app.is_connected = Some(STUB_CONNECTED);
        app.get_form_spec = Some(STUB_FORM_SPEC);
        let before = RUN_CALLS.load(std::sync::atomic::Ordering::SeqCst);
        execute_or_dialog(
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &["QUIET=no".to_string(), "upload".to_string()],
        );
        assert!(matches!(app.dialog, Some(Dialog::Form(_))));
        assert_eq!(RUN_CALLS.load(std::sync::atomic::Ordering::SeqCst), before);
    }

    #[test]
    fn needs_message_form_detects_missing_message_text() {
        let v = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(needs_message_form(&v(&["msg"])));
        assert!(needs_message_form(&v(&["msg", "alice"])));
        assert!(needs_message_form(&v(&["reply"])));
        assert!(needs_message_form(&v(&["msg", "-m", "   "])));
        assert!(needs_message_form(&v(&["msg", "--message="])));
        assert!(!needs_message_form(&v(&["msg", "-m", "hi"])));
        assert!(!needs_message_form(&v(&["msg", "alice", "-m", "hi"])));
        assert!(!needs_message_form(&v(&["msg", "--message=hi"])));
        assert!(!needs_message_form(&v(&["reply", "--message=hi"])));
        assert!(!needs_message_form(&v(&["msg", "-m", "hi", "alice"])));
        assert!(!needs_message_form(&v(&["kick", "alice"])));
    }

    #[test]
    fn msg_without_text_opens_multiline_form_unless_external_editor_is_preferred() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        *STUB_FORM_CMDS.lock().unwrap() = vec!["msg".to_string(), "reply".to_string()];
        let mut app = App::new();
        app.is_connected = Some(STUB_CONNECTED);
        app.get_form_spec = Some(STUB_FORM_SPEC);
        app.prefer_cli = true;

        // PREFER_EXTERNAL_EDITOR off (default): open the form instead of the editor.
        execute_or_dialog(&mut app, &STUB_RUN, &STUB_DRAIN, &["msg".to_string()]);
        let Some(Dialog::Form(form)) = &app.dialog else { panic!("expected form dialog") };
        assert_eq!(form.spec.cmd, "msg");
        app.dialog = None;

        execute_or_dialog(&mut app, &STUB_RUN, &STUB_DRAIN, &["reply".to_string()]);
        let Some(Dialog::Form(form)) = &app.dialog else { panic!("expected reply form") };
        assert_eq!(form.spec.cmd, "reply");
        app.dialog = None;

        // PREFER_EXTERNAL_EDITOR on: behave as today (the plugin opens the editor).
        app.external_editor = true;
        let before = RUN_CALLS.load(std::sync::atomic::Ordering::SeqCst);
        execute_or_dialog(&mut app, &STUB_RUN, &STUB_DRAIN, &["msg".to_string()]);
        assert!(app.dialog.is_none());
        assert_eq!(RUN_CALLS.load(std::sync::atomic::Ordering::SeqCst), before + 1);
    }

    #[test]
    fn msg_with_users_prefills_the_users_field_of_the_message_form() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 80, height: 24 });
        let mut app = App::new();
        let groups = builtin_groups();
        app.open_form(&stub_spec(
            "msg",
            "msg ",
            vec![stub_field(false, false), stub_field(true, false)],
        ));
        prefill_message_users(&mut app, &["msg".to_string(), "alice".to_string()]);
        let Some(Dialog::Form(form)) = &app.dialog else { panic!("expected form") };
        assert_eq!(form.values[0], "alice");
        // Keep the harness variable used so the helper signature stays covered.
        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 80, height: 24 })),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
    }

    #[test]
    fn multiline_form_field_inserts_newlines_and_ctrl_enter_submits() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        RAN_ARGV.lock().unwrap().clear();
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 80, height: 24 });
        let mut app = App::new();
        app.is_connected = Some(STUB_CONNECTED);
        let groups = builtin_groups();
        app.open_form(&FormSpec {
            title: "Message".into(),
            cmd: "reply".into(),
            prefill: "reply ".into(),
            fields: vec![FormField {
                label: "Message:".into(),
                required: true,
                secret: false,
                kind: FieldKind::Multiline,
                flag: String::new(),
                split: false,
            }],
        });
        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 80, height: 24 })),
            &mut app,
            &RECORD_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
        }
        for input in [Input::Text("line1"), Input::Keyboard(vk::RETURN), Input::Text("line2")] {
            draw(&mut tui, Some(input), &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
            while tui.needs_settling() {
                draw(&mut tui, None, &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
            }
        }
        let Some(Dialog::Form(form)) = &app.dialog else { panic!("form stays open after Enter") };
        // Windows 的 TextBuffer 用 CRLF 表示换行；比较前统一为 LF。
        assert_eq!(form.values[0].replace("\r\n", "\n"), "line1\nline2");
        assert!(RAN_ARGV.lock().unwrap().is_empty());

        draw(
            &mut tui,
            Some(Input::Keyboard(kbmod::CTRL | vk::RETURN)),
            &mut app,
            &RECORD_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
        }
        assert!(app.dialog.is_none(), "Ctrl+Enter submits the multi-line form");
        let ran = RAN_ARGV.lock().unwrap().clone();
        assert_eq!(
            ran,
            vec![vec!["reply".to_string(), "-m".to_string(), "line1\nline2".to_string()]]
        );
    }

    #[test]
    fn form_argv_msg_splits_users_and_flags_message() {
        let argv = form_argv(&stub_spec("msg", "", vec![]), &["alice bob".into(), "hello".into()]);
        assert_eq!(
            argv,
            vec![
                "msg".to_string(),
                "alice".to_string(),
                "bob".to_string(),
                "-m".to_string(),
                "hello".to_string()
            ]
        );
    }

    #[test]
    fn form_argv_msg_omits_empty_users() {
        let argv = form_argv(&stub_spec("msg", "", vec![]), &["".into(), "hi".into()]);
        assert_eq!(argv, vec!["msg".to_string(), "-m".to_string(), "hi".to_string()]);
    }

    #[test]
    fn form_argv_two_arg_commands() {
        assert_eq!(
            form_argv(&stub_spec("mv", "", vec![]), &["a".into(), "b".into()]),
            vec!["mv".to_string(), "a".to_string(), "b".to_string()]
        );
        assert_eq!(
            form_argv(&stub_spec("cp", "", vec![]), &["x".into(), "y".into()]),
            vec!["cp".to_string(), "x".to_string(), "y".to_string()]
        );
    }

    #[test]
    fn form_argv_workspace_switch_and_plugin_load() {
        assert_eq!(
            form_argv(&stub_spec("workspace switch", "", vec![]), &["dev".into()]),
            vec!["workspace".to_string(), "switch".to_string(), "dev".to_string()]
        );
        assert_eq!(
            form_argv(&stub_spec("load", "", vec![]), &["foo".into()]),
            vec!["load".to_string(), "plugin".to_string(), "foo".to_string()]
        );
        assert_eq!(
            form_argv(&stub_spec("unload", "", vec![]), &["foo".into()]),
            vec!["unload".to_string(), "plugin".to_string(), "foo".to_string()]
        );
    }

    #[test]
    fn form_argv_shell_splits_command_line() {
        let argv = form_argv(&stub_spec("shell", "", vec![]), &["ls -la".into()]);
        assert_eq!(argv, vec!["shell".to_string(), "ls".to_string(), "-la".to_string()]);
    }

    #[test]
    fn form_argv_schedule_msg_flags_message_and_users() {
        let argv = form_argv(
            &stub_spec("schedule_msg", "", vec![]),
            &["+5m".into(), "hi".into(), "alice bob".into()],
        );
        assert_eq!(
            argv,
            vec![
                "schedule_msg".to_string(),
                "+5m".to_string(),
                "alice".to_string(),
                "bob".to_string(),
                "-m".to_string(),
                "hi".to_string()
            ]
        );
    }

    #[test]
    fn form_argv_namespace_load_unload() {
        assert_eq!(
            form_argv(&stub_spec("load namespace", "", vec![]), &["net".into()]),
            vec!["load".to_string(), "namespace".to_string(), "net".to_string()]
        );
        assert_eq!(
            form_argv(&stub_spec("unload namespace", "", vec![]), &["net".into()]),
            vec!["unload".to_string(), "namespace".to_string(), "net".to_string()]
        );
    }

    #[test]
    fn form_argv_settings_key_value() {
        assert_eq!(
            form_argv(&stub_spec("set", "", vec![]), &["k".into(), "v".into()]),
            vec!["set".to_string(), "k".to_string(), "v".to_string()]
        );
        // setg 的 value 可选：留空时只带 key。
        assert_eq!(
            form_argv(&stub_spec("setg", "", vec![]), &["k".into(), "".into()]),
            vec!["setg".to_string(), "k".to_string()]
        );
        assert_eq!(
            form_argv(&stub_spec("get", "", vec![]), &["k".into()]),
            vec!["get".to_string(), "k".to_string()]
        );
    }

    #[test]
    fn form_argv_extra_single_arg_commands() {
        assert_eq!(
            form_argv(&stub_spec("unban", "", vec![]), &["u@h".into()]),
            vec!["unban".to_string(), "u@h".to_string()]
        );
        assert_eq!(
            form_argv(&stub_spec("op", "", vec![]), &["u@h".into()]),
            vec!["op".to_string(), "u@h".to_string()]
        );
        assert_eq!(
            form_argv(&stub_spec("mkdir", "", vec![]), &["docs".into()]),
            vec!["mkdir".to_string(), "docs".to_string()]
        );
        assert_eq!(
            form_argv(&stub_spec("cancel", "", vec![]), &["3".into()]),
            vec!["cancel".to_string(), "3".to_string()]
        );
        assert_eq!(
            form_argv(&stub_spec("unset", "", vec![]), &["k".into()]),
            vec!["unset".to_string(), "k".to_string()]
        );
        assert_eq!(
            form_argv(&stub_spec("unsetg", "", vec![]), &["k".into()]),
            vec!["unsetg".to_string(), "k".to_string()]
        );
        // 可选频点留空：只发命令本身。
        assert_eq!(
            form_argv(&stub_spec("freq_info", "", vec![]), &["".into()]),
            vec!["freq_info".to_string()]
        );
    }

    #[test]
    fn split_path_prefix_splits_parent_and_base() {
        assert_eq!(split_path_prefix("docs/rep"), ("docs/", "rep"));
        assert_eq!(split_path_prefix("rep"), ("", "rep"));
        assert_eq!(split_path_prefix("/abs/p"), ("/abs/", "p"));
    }

    #[test]
    fn split_host_port_separates_numeric_port() {
        assert_eq!(
            split_host_port("127.0.0.1:50051"),
            ("127.0.0.1".to_string(), Some("50051".to_string()))
        );
        assert_eq!(
            split_host_port("  example.com:8080  "),
            ("example.com".to_string(), Some("8080".to_string()))
        );
        // 末段非数字：整串视为 host，不拆端口。
        assert_eq!(split_host_port("example.com:http"), ("example.com:http".to_string(), None));
        assert_eq!(split_host_port("127.0.0.1"), ("127.0.0.1".to_string(), None));
    }

    #[test]
    fn needs_connection_classifies_cloud_and_local() {
        // 云端 RPC 命令。
        for cmd in [
            "join_freq",
            "create_freq",
            "msg",
            "reply",
            "call",
            "ls",
            "upload",
            "download",
            "kick",
            "ban",
            "op",
            "freq_info",
            "ping",
            "status",
            "whoami",
            "route",
            "foreground",
            "away",
            "notifications",
            "pwd",
        ] {
            assert!(needs_connection(cmd), "{cmd} should require connection");
        }
        // 本地命令（含复合命令首词）。
        for cmd in [
            "workspace switch",
            "workspace new",
            "load",
            "unload",
            "load namespace",
            "unload namespace",
            "shell",
            "setg",
            "getg",
            "set",
            "get",
            "unset",
            "unsetg",
            "lcd",
            "lls",
            "lpwd",
        ] {
            assert!(!needs_connection(cmd), "{cmd} should be local");
        }
    }

    #[test]
    fn builtin_groups_hold_only_exit_and_info_dialogs() {
        let groups = builtin_groups();
        let find = |name: &str| groups.iter().find(|g| g.name == name).expect(name);
        let labels = |g: &MenuGroup| g.items.iter().map(|i| i.label.clone()).collect::<Vec<_>>();

        // File: only the local exit command; business groups are registry-driven.
        assert_eq!(labels(find("File")), vec!["Exit".to_string()]);

        // Help group: About / Copyright / License / Help info dialogs.
        let help = labels(find("Help"));
        assert_eq!(
            help,
            vec![
                "About".to_string(),
                "Copyright".to_string(),
                "License".to_string(),
                "Help".to_string()
            ]
        );

        // Built-in accelerators must be unique.
        let mut accels: Vec<char> = groups.iter().map(|g| g.accel).collect();
        accels.sort();
        assert!(!accels.windows(2).any(|w| w[0] == w[1]), "duplicate accel");
    }

    #[test]
    fn command_arg_kind_maps_path_commands() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        stub_command_table(&mut app);
        // kind: MEMBER=1, REMOTE_PATH=2, LOCAL_PATH=3, NO_COMPLETION=8。
        *STUB_ARG_SPEC.lock().unwrap() = vec![
            ("ls".to_string(), 1, 2, String::new()),
            ("rm".to_string(), 1, 2, String::new()),
            ("mv".to_string(), 2, 2, String::new()),
            ("cp".to_string(), 1, 2, String::new()),
            ("checksum".to_string(), 1, 2, String::new()),
            ("upload".to_string(), 1, 3, String::new()),
            ("upload".to_string(), 2, 2, String::new()),
            ("download".to_string(), 1, 2, String::new()),
            ("download".to_string(), 2, 3, String::new()),
            ("lcd".to_string(), 1, 3, String::new()),
            ("msg".to_string(), 1, 1, String::new()),
            ("msg".to_string(), 2, 8, String::new()),
            ("kick".to_string(), 1, 1, String::new()),
            ("status".to_string(), 1, 8, String::new()),
            ("reply".to_string(), 1, 8, String::new()),
            ("ping".to_string(), 1, 8, String::new()),
        ];
        let mut kind_of = |input: &str| {
            app.input = input.into();
            app.completion_context().kind
        };
        assert_eq!(kind_of("ls x"), FieldKind::RemotePath);
        assert_eq!(kind_of("rm x"), FieldKind::RemotePath);
        assert_eq!(kind_of("mv x y"), FieldKind::RemotePath);
        assert_eq!(kind_of("cp x"), FieldKind::RemotePath);
        assert_eq!(kind_of("checksum x"), FieldKind::RemotePath);
        assert_eq!(kind_of("upload l"), FieldKind::LocalPath);
        assert_eq!(kind_of("upload l r"), FieldKind::RemotePath);
        assert_eq!(kind_of("download r"), FieldKind::RemotePath);
        assert_eq!(kind_of("download r l"), FieldKind::LocalPath);
        assert_eq!(kind_of("lcd d"), FieldKind::LocalPath);
        assert_eq!(kind_of("msg a"), FieldKind::Member);
        assert_eq!(kind_of("msg a b"), FieldKind::NoCompletion);
        assert_eq!(kind_of("kick u"), FieldKind::Member);
        // 状态词 / 自由文本 / 无参命令不得补全成员名。
        assert_eq!(kind_of("away s"), FieldKind::NoCompletion);
        assert_eq!(kind_of("reply m"), FieldKind::NoCompletion);
        assert_eq!(kind_of("status x"), FieldKind::NoCompletion);
    }

    #[test]
    fn local_candidates_filters_and_marks_dirs() {
        let dir = std::env::temp_dir().join(format!("tc_comp_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("alpha.txt"), b"").unwrap();
        std::fs::write(dir.join("beta.md"), b"").unwrap();
        let parent = dir.to_string_lossy().to_string() + "/";
        assert_eq!(local_candidates(&parent, "al"), vec![format!("{parent}alpha.txt")]);
        assert_eq!(local_candidates(&parent, "su"), vec![format!("{parent}sub/")]);
        // 非根目录候选应带上上级目录入口；前缀不匹配 `..` 时被过滤。
        let all = local_candidates(&parent, "");
        assert!(all.contains(&format!("{parent}../")));
        assert!(!local_candidates(&parent, "al").iter().any(|c| c.ends_with("../")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn has_cmd_line(app: &App, text: &str) -> bool {
        app.log.iter().any(|l| l.kind == LineKind::Cmd && l.text == format!("tc> {text}"))
    }

    #[test]
    fn dangerous_classifies_destructive_commands() {
        for cmd in ["disband", "kick", "ban", "rm"] {
            assert!(is_dangerous(cmd), "{cmd} should be dangerous");
        }
        for cmd in ["msg", "unban", "unignore", "deop", "trop", "leave_freq", "join_freq", "help"] {
            assert!(!is_dangerous(cmd), "{cmd} should not be dangerous");
        }
    }

    #[test]
    fn feedback_requires_confirmation_and_appends_the_flag() {
        // #184: the TUI asks before collecting; the confirmed run must carry
        // `--confirm` so the plugin delivers the staged report instead of
        // collecting a second one. The REPL path never goes through here.
        assert!(needs_confirm("feedback"));
        let argv = vec!["feedback".to_string()];
        assert_eq!(confirm_argv("feedback", &argv), vec!["feedback", "--confirm"]);
        // An explicit `--confirm` is not duplicated.
        let flagged = vec!["feedback".to_string(), "--confirm".to_string()];
        assert_eq!(confirm_argv("feedback", &flagged), flagged);
        // Other destructive commands keep their argv untouched.
        let kick = vec!["kick".to_string(), "alice".to_string()];
        assert_eq!(confirm_argv("kick", &kick), kick);
        assert!(!needs_confirm("msg"));
    }

    #[test]
    fn confirm_message_mentions_target() {
        assert!(confirm_message("disband", &["disband".into()]).contains("cannot be undone"));
        assert_eq!(confirm_message("kick", &["kick".into(), "alice".into()]), "Really kick alice?");
        assert_eq!(confirm_message("ban", &["ban".into(), "bob".into()]), "Really ban bob?");
        assert_eq!(
            confirm_message("rm", &["rm".into(), "dir/file".into()]),
            "Really remove remote file dir/file?"
        );
    }


    static CONN_TEST_OPTS: std::sync::Mutex<Vec<(String, String)>> =
        std::sync::Mutex::new(Vec::new());
    extern "C" fn stub_conn_option(
        key: &safer_ffi::String,
        out: Out<'_, TaggedOption<safer_ffi::String>>,
    ) -> cli_core_types::Result {
        let needle = key.to_string();
        let value = CONN_TEST_OPTS
            .lock()
            .unwrap()
            .iter()
            .find(|(k, _)| k == &needle)
            .map(|(_, v)| v.clone());
        out.write(value.map(|v| v.into()).into());
        cli_core_types::Result::success()
    }
    const STUB_CONN_OPTION: GetOptionFn = stub_conn_option;

    /// #230: a unified form draws every field in the same modal at once and
    /// Tab / Shift+Tab move focus between them before the final Enter submits.
    #[cfg(debug_assertions)]
    #[test]
    fn unified_form_renders_all_fields_at_once_and_tab_moves_focus() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        RAN_ARGV.lock().unwrap().clear();
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 90, height: 28 });
        let mut app = App::new();
        let groups = builtin_groups();
        app.open_form(&stub_spec(
            "create_freq",
            "create_freq ",
            vec![stub_field(true, false), stub_field(false, true)],
        ));
        if let Some(Dialog::Form(form)) = app.dialog.as_mut() {
            form.spec.fields[0].label = "Frequency:".into();
            form.spec.fields[1].label = "Password:".into();
        }
        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 90, height: 28 })),
            &mut app,
            &RECORD_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
        }
        let labels: Vec<String> =
            tui.testing_find("dlg-prompt").into_iter().map(|n| n.text).collect();
        assert!(labels.iter().any(|t| t == "Frequency:"), "first label painted: {labels:?}");
        assert!(labels.iter().any(|t| t == "Password:"), "second label painted: {labels:?}");
        let inputs = tui.testing_find("dlg-input");
        assert_eq!(inputs.len(), 2, "both fields render in one modal");
        let first = inputs.iter().find(|n| n.text.contains("Frequency")).or(inputs.first());
        assert!(first.is_some());
        let focused: Vec<_> = inputs.iter().filter(|n| n.focused).collect();
        assert_eq!(focused.len(), 1, "exactly one field has focus");
        let first_y = inputs.iter().map(|n| n.y).min().unwrap();
        assert_eq!(focused[0].y, first_y, "first field starts focused");

        draw(
            &mut tui,
            Some(Input::Text("room")),
            &mut app,
            &RECORD_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
        }
        draw(
            &mut tui,
            Some(Input::Keyboard(vk::TAB)),
            &mut app,
            &RECORD_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
        }
        let Some(Dialog::Form(form)) = app.dialog.as_ref() else { panic!("form stays open") };
        assert_eq!(form.focus, 1, "Tab moves to the next field");
        assert_eq!(form.values[0], "room");
        let inputs = tui.testing_find("dlg-input");
        let second = inputs.iter().find(|n| n.focused).expect("second field focused");
        let max_y = inputs.iter().map(|n| n.y).max().unwrap();
        assert_eq!(second.y, max_y, "focus moved to the lower field");

        draw(
            &mut tui,
            Some(Input::Text("secret")),
            &mut app,
            &RECORD_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
        }
        draw(
            &mut tui,
            Some(Input::Keyboard(vk::RETURN)),
            &mut app,
            &RECORD_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
        }
        assert!(app.dialog.is_none(), "Enter on the last field submits");
        assert_eq!(
            RAN_ARGV.lock().unwrap().clone(),
            vec![vec!["create_freq".to_string(), "room".to_string(), "secret".to_string()]]
        );
    }

    /// #230: auto-derived forms assemble option flags and split multi-value
    /// arguments without per-command host branches.
    #[test]
    fn auto_form_argv_uses_flags_and_split_values() {
        let spec = FormSpec {
            title: "Rename".into(),
            cmd: "tools rename".into(),
            prefill: "tools rename ".into(),
            fields: vec![
                FormField {
                    label: "NAME".into(),
                    required: true,
                    secret: false,
                    kind: FieldKind::Plain,
                    flag: String::new(),
                    split: false,
                },
                FormField {
                    label: "TARGET".into(),
                    required: false,
                    secret: false,
                    kind: FieldKind::Plain,
                    flag: "--target".into(),
                    split: false,
                },
                FormField {
                    label: "TAGS".into(),
                    required: false,
                    secret: false,
                    kind: FieldKind::Plain,
                    flag: "--tags".into(),
                    split: true,
                },
            ],
        };
        let argv = form_argv(&spec, &["new".into(), "dir".into(), "a b".into()]);
        assert_eq!(
            argv,
            vec!["tools", "rename", "new", "--target", "dir", "--tags", "a", "b"]
        );
    }

    /// #230: nested multi-word commands (three tokens) open their form only
    /// when no trailing arguments were typed.
    #[test]
    fn nested_command_opens_form_only_without_arguments() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        *STUB_FORM_CMDS.lock().unwrap() = vec!["ui component remove".to_string()];
        let mut app = App::new();
        app.get_form_spec = Some(STUB_FORM_SPEC);
        let cmd = vec!["ui".to_string(), "component".to_string(), "remove".to_string()];
        execute_or_dialog(&mut app, &STUB_RUN, &STUB_DRAIN, &cmd);
        let Some(Dialog::Form(form)) = &app.dialog else {
            panic!("nested command form should open");
        };
        assert_eq!(form.spec.cmd, "ui component remove");

        let mut app = App::new();
        app.get_form_spec = Some(STUB_FORM_SPEC);
        let mut with_arg = cmd.clone();
        with_arg.push("notification".into());
        execute_or_dialog(&mut app, &STUB_RUN, &STUB_DRAIN, &with_arg);
        assert!(app.dialog.is_none(), "with arguments the form is not opened");
    }

    /// #231/#243: connect uses the unified form prefilled from settings,
    /// and submitting writes every connection option (including password) before connecting.
    #[cfg(debug_assertions)]
    #[test]
    fn connect_form_shows_all_fields_and_submits_settings() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        RAN_ARGV.lock().unwrap().clear();
        {
            let mut opts = CONN_TEST_OPTS.lock().unwrap();
            opts.clear();
            opts.push(("SERVER".into(), "example.com".into()));
            opts.push(("PORT".into(), "50051".into()));
            opts.push(("USERNAME".into(), "nick".into()));
            opts.push(("VERIFY_SERVER_CERTIFICATE".into(), "on".into()));
            opts.push(("SERVER_CA_CERTIFICATE".into(), "/tmp/ca.pem".into()));
            opts.push(("SERVER_PASSWORD".into(), "pw".into()));
        }
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 90, height: 30 });
        let mut app = App::new();
        app.get_option = Some(STUB_CONN_OPTION);
        let groups = builtin_groups();
        execute_or_dialog(&mut app, &RECORD_RUN, &STUB_DRAIN, &["connect".to_string()]);
        let Some(Dialog::Form(form)) = app.dialog.as_ref() else {
            panic!("connect opens the unified form");
        };
        assert_eq!(form.spec.cmd, "connect");
        assert_eq!(form.spec.fields.len(), 5);
        assert!(form.spec.fields[4].secret, "server password is a masked field");
        assert_eq!(
            form.values,
            vec!["example.com:50051", "nick", "on", "/tmp/ca.pem", "pw"]
        );
        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 90, height: 30 })),
            &mut app,
            &RECORD_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
        }
        let labels: Vec<String> =
            tui.testing_find("dlg-prompt").into_iter().map(|n| n.text).collect();
        assert_eq!(labels.len(), 5, "all connect fields are visible at once: {labels:?}");
        assert!(labels.iter().any(|t| t.contains("Server")), "{labels:?}");
        assert!(labels.iter().any(|t| t.contains("Nickname")), "{labels:?}");
        assert!(labels.iter().any(|t| t.contains("certificate")), "{labels:?}");
        assert!(labels.iter().any(|t| t.contains("password")), "{labels:?}");
        assert_eq!(tui.testing_find("dlg-input").len(), 5);

        if let Some(Dialog::Form(form)) = app.dialog.as_mut() {
            form.values[1] = "new-nick".into();
            form.values[2] = "off".into();
        }
        finish_form(&mut app, &RECORD_RUN, &STUB_DRAIN);
        assert_eq!(
            RAN_ARGV.lock().unwrap().clone(),
            vec![
                vec!["setg".to_string(), "SERVER".to_string(), "example.com".to_string()],
                vec!["setg".to_string(), "PORT".to_string(), "50051".to_string()],
                vec!["setg".to_string(), "USERNAME".to_string(), "new-nick".to_string()],
                vec![
                    "setg".to_string(),
                    "VERIFY_SERVER_CERTIFICATE".to_string(),
                    "off".to_string()
                ],
                vec![
                    "setg".to_string(),
                    "SERVER_CA_CERTIFICATE".to_string(),
                    "/tmp/ca.pem".to_string()
                ],
                vec!["setg".to_string(), "SERVER_PASSWORD".to_string(), "pw".to_string()],
                vec!["connect".to_string()],
            ]
        );
        CONN_TEST_OPTS.lock().unwrap().clear();
    }
