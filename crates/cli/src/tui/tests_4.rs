    #[test]
    fn drain_background_honors_silent_flag() {
        let mut app = App::new();
        let before = app.log.len();

        // 静默回填：只累积回填文本，不写日志。
        app.drain_background("  alice  AliceA", true);
        assert_eq!(app.log.len(), before);
        assert!(app.worker_output.contains("alice"));

        // 非静默：正常回显到输出区。
        app.drain_background("visible result", false);
        assert!(app.log.iter().any(|l| l.text == "visible result"));
    }

    #[test]
    fn job_result_applies_member_side_effects() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        app.worker_output = "  alice   AliceA  @+\n  bob     BobB  away\n".to_string();
        let job = JobResult {
            code: 0,
            message: String::new(),
            argv: vec!["active_users".to_string()],
            silent: false,
        };
        apply_job_result(&mut app, job);
        assert_eq!(app.members, vec!["AliceA".to_string(), "BobB".to_string()]);
        assert!(app.worker_output.is_empty());
    }

    #[test]
    fn join_success_schedules_roster_refresh() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        app.username = "alice".to_string();
        let job = JobResult {
            code: 0,
            message: String::new(),
            argv: vec!["join_freq".to_string(), "1.0".to_string()],
            silent: false,
        };
        apply_job_result(&mut app, job);
        assert!(app.pending_roster, "successful join schedules a roster fetch");
        assert!(app.members.iter().any(|m| m == "alice"));
    }

    #[test]
    fn join_failure_does_not_schedule_roster_refresh() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        let job = JobResult {
            code: 1,
            message: "join failed".into(),
            argv: vec!["join_freq".to_string(), "1.0".to_string()],
            silent: false,
        };
        apply_job_result(&mut app, job);
        assert!(!app.pending_roster);
    }

    #[test]
    fn session_switch_success_clears_old_members_and_refetches() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        app.members = vec!["old-a".to_string().into(), "old-b".to_string().into()];
        apply_member_side_effects(
            &mut app,
            &["sessions".into(), "interact".into(), "1.0".into()],
            "",
            true,
        );
        assert!(app.members.is_empty(), "switch drops the previous roster");
        assert!(app.pending_roster, "switch refetches the target roster");
    }

    #[test]
    fn join_success_updates_the_freq_snapshot() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        apply_member_side_effects(&mut app, &["join_freq".into(), "2.0".into()], "", true);
        assert_eq!(app.current_freq.as_deref(), Some("2.0"));
        apply_member_side_effects(&mut app, &["disband".into()], "", true);
        assert_eq!(app.current_freq, None);
    }

    /// E.17: the wheel over the sidebar belongs to the sidebar's scrollarea, the
    /// chat log must not hijack it (and vice versa).
    #[test]
    fn wheel_over_the_sidebar_does_not_scroll_the_chat_log() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 80, height: 24 });
        let mut app = App::new();
        for i in 0..200 {
            app.log.push(ChatLine { text: format!("line {i}"), kind: LineKind::System });
        }
        let groups = builtin_groups();
        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 80, height: 24 })),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }

        let sidebar = tui.testing_find("sidebar-scroll");
        assert!(!sidebar.is_empty(), "sidebar scrollarea is rendered");
        let over_sidebar = Point { x: sidebar[0].x + 4, y: sidebar[0].y + sidebar[0].height / 2 };
        let over_chat = Point { x: 60, y: sidebar[0].y + sidebar[0].height / 2 };
        let wheel = |position: Point| input::InputMouse {
            state: input::InputMouseState::None,
            modifiers: kbmod::NONE,
            position,
            scroll: Point { x: 0, y: -1 },
            drag: false,
        };

        draw(
            &mut tui,
            Some(Input::Mouse(wheel(over_sidebar))),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }
        assert!(app.follow, "wheel over the sidebar leaves the chat pinned to the bottom");
        assert_eq!(app.scroll_y, 0);

        draw(
            &mut tui,
            Some(Input::Mouse(wheel(over_chat))),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }
        assert!(!app.follow, "wheel over the chat log scrolls back through it");
        assert!(app.scroll_y > 0);
    }

    /// E.11: clicking the status row toggles the timestamp format via `clock`.
    #[test]
    fn clicking_the_status_row_queues_a_clock_toggle() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 80, height: 24 });
        let mut app = App::new();
        let groups = builtin_groups();
        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 80, height: 24 })),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }

        // The prompt still owns the keyboard: a clickable status row must not
        // steal focus away from the input field.
        draw(&mut tui, Some(Input::Text("hi")), &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }
        assert_eq!(app.input, "hi");
        app.input.clear();

        let row = tui.testing_find("status");
        assert!(!row.is_empty(), "status row node is rendered");
        let center = Point { x: row[0].x + row[0].width / 2, y: row[0].y + row[0].height / 2 };
        let mouse = |state: input::InputMouseState| input::InputMouse {
            state,
            modifiers: kbmod::NONE,
            position: center,
            scroll: Point { x: 0, y: 0 },
            drag: false,
        };
        for state in [input::InputMouseState::Left, input::InputMouseState::None] {
            draw(
                &mut tui,
                Some(Input::Mouse(mouse(state))),
                &mut app,
                &RECORD_RUN,
                &STUB_DRAIN,
                &groups,
            );
        }
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
        }
        // The queued command is dispatched at the end of the frame that queued it,
        // so assert on what actually ran instead of the (already cleared) slot.
        let ran: Vec<Vec<String>> = RAN_ARGV.lock().unwrap().clone();
        assert!(
            ran.iter().any(|argv| argv == &["clock".to_string(), "toggle".to_string()]),
            "clicking the status row runs `clock toggle`, got {ran:?}"
        );
    }

    /// E.7: a failed join must leave the status-bar snapshot alone (#210).
    #[test]
    fn failed_join_keeps_the_previous_freq_snapshot() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        app.current_freq = Some("1.0".to_string());
        apply_member_side_effects(&mut app, &["join_freq".into(), "2.0".into()], "", false);
        assert_eq!(app.current_freq.as_deref(), Some("1.0"));
    }

    #[test]
    fn session_switch_failure_keeps_members() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        app.members = vec!["old-a".to_string().into()];
        apply_member_side_effects(
            &mut app,
            &["sessions".into(), "interact".into(), "1.0".into()],
            "",
            false,
        );
        assert_eq!(app.members, vec!["old-a".to_string()]);
        assert!(!app.pending_roster);
    }

    #[test]
    fn moderation_success_schedules_roster_refresh() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        for cmd in ["kick", "ban", "unban", "op", "deop", "trop"] {
            let mut app = App::new();
            apply_member_side_effects(&mut app, &[cmd.to_string(), "alice".to_string()], "", true);
            assert!(app.pending_roster, "{cmd} should refetch the roster");
        }
    }

    #[test]
    fn mute_success_does_not_schedule_roster_refresh() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        let mut app = App::new();
        apply_member_side_effects(&mut app, &["mute".into(), "alice".into()], "", true);
        assert!(!app.pending_roster);
    }

    #[test]
    fn plugin_list_backfills_sidebar_plugins() {
        let mut app = App::new();
        apply_member_side_effects(
            &mut app,
            &["plugin".into(), "list".into()],
            "  cli-standard (command: std)",
            true,
        );
        assert_eq!(app.plugins.len(), 1);
        assert_eq!(app.plugins[0].name, "cli-standard");
        assert_eq!(app.plugins[0].namespace, "std");
    }

    #[test]
    fn show_plugins_backfills_sidebar_plugins() {
        let mut app = App::new();
        apply_member_side_effects(
            &mut app,
            &["show".into(), "plugins".into()],
            "  cli-standard (command: std)",
            true,
        );
        assert_eq!(app.plugins.len(), 1);
    }

    #[test]
    fn sidebar_plugin_namespace_marks_active_with_star() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);

        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 100, height: 30 });
        let mut app = App::new();
        let groups = builtin_groups();
        app.side_sections = vec![ui_registry::RegSideSection {
            id: "plugins".to_string(),
            title: "Plugins".to_string(),
            default_open: true,
            source: "plugins".to_string(),
        }];
        app.side_items = vec![];
        app.plugins = vec![
            PluginEntry {
                name: "cli-standard".to_string(),
                namespace: "std".to_string(),
                active: true,
            },
            PluginEntry { name: "extra".to_string(), namespace: "xns".to_string(), active: false },
        ];

        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 100, height: 30 })),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }

        let nodes = tui.testing_nodes();
        assert!(
            nodes.iter().any(|n| n.text.contains("std*")),
            "mounted namespace renders trailing star: {nodes:?}"
        );
        assert!(
            nodes.iter().any(|n| n.text.contains("xns") && !n.text.contains("xns*")),
            "loaded-but-unmounted namespace renders no star: {nodes:?}"
        );
    }

    #[test]
    fn plugin_mutation_always_schedules_plugin_refresh() {
        for cmd in ["plugin", "namespace", "load", "unload"] {
            for success in [true, false] {
                let mut app = App::new();
                apply_member_side_effects(&mut app, &[cmd.to_string(), "x".into()], "", success);
                assert!(app.pending_plugins, "{cmd} should refetch the plugin list");
                assert!(app.pending_ui, "{cmd} should re-read the menu/sidebar registry");
            }
        }
    }

    #[test]
    fn ctrlc_without_running_command_does_not_interrupt_or_quit() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        INTERRUPT_CALLS.store(0, std::sync::atomic::Ordering::SeqCst);
        let mut app = App::new();
        app.set_interrupted = Some(STUB_SET_INT);

        // 无后台命令在跑：Ctrl+C 不置中断标志，也不退出（退出仍走 Ctrl+Q）。
        assert!(!app.interrupt_command());
        assert!(!app.exit);
        assert_eq!(INTERRUPT_CALLS.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert!(app.log.iter().all(|l| !l.text.contains("Interrupting")));
    }

    #[test]
    fn fire_interrupt_signals_core_and_notifies() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        INTERRUPT_CALLS.store(0, std::sync::atomic::Ordering::SeqCst);
        let mut app = App::new();
        app.set_interrupted = Some(STUB_SET_INT);

        app.fire_interrupt();
        assert_eq!(INTERRUPT_CALLS.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(app.log.iter().any(|l| l.text.contains("Interrupting current command")));
    }

    /// After a mouse-selected completion, focus must return to the input box
    /// instead of staying on the suggestion item.
    #[cfg(debug_assertions)]
    #[test]
    fn refocus_after_accept_returns_focus_to_input() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 100, height: 30 });
        let mut app = App::new();
        let groups = builtin_groups();
        app.completions = vec!["server".to_string()];
        app.comp_idx = 0;
        app.completion_active = true;
        app.refocus_input = true;
        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 100, height: 30 })),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }
        assert!(!app.refocus_input, "refocus flag consumed");
        let cmd = tui.testing_find("cmd");
        assert!(!cmd.is_empty(), "input box rendered");
        assert!(cmd.iter().any(|n| n.focused), "focus returned to the input box");
    }

    /// A real two-click mouse accept on a suggestion must leave focus on the
    /// input box, not on the suggestion item.
    #[cfg(debug_assertions)]
    #[test]
    fn mouse_click_accept_completion_returns_focus_to_input() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 100, height: 30 });
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_COMMANDS.lock().unwrap() = vec!["server".to_string()];
        let groups = builtin_groups();
        app.input = "se".to_string();
        app.completions = vec!["server".to_string()];
        app.comp_idx = 0;
        app.completion_active = true;
        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 100, height: 30 })),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }

        let item = tui.testing_find("item");
        assert!(!item.is_empty(), "suggestion rendered");
        let center = Point { x: item[0].x + item[0].width / 2, y: item[0].y + item[0].height / 2 };
        let mouse = |state: input::InputMouseState| input::InputMouse {
            state,
            modifiers: kbmod::NONE,
            position: center,
            scroll: Point { x: 0, y: 0 },
            drag: false,
        };

        // First click selects the item; second click activates it.
        for _ in 0..2 {
            draw(
                &mut tui,
                Some(Input::Mouse(mouse(input::InputMouseState::Left))),
                &mut app,
                &STUB_RUN,
                &STUB_DRAIN,
                &groups,
            );
            while tui.needs_settling() {
                draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
            }
            draw(
                &mut tui,
                Some(Input::Mouse(mouse(input::InputMouseState::None))),
                &mut app,
                &STUB_RUN,
                &STUB_DRAIN,
                &groups,
            );
            while tui.needs_settling() {
                draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
            }
        }

        let cmd = tui.testing_find("cmd");
        assert!(!cmd.is_empty(), "input box rendered");
        assert!(
            cmd.iter().any(|n| n.focused),
            "focus returned to the input box after mouse accept"
        );
    }

    /// Accepting a completion with Tab must keep focus in the input box.
    #[cfg(debug_assertions)]
    #[test]
    fn tab_accept_completion_keeps_focus_in_input() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 100, height: 30 });
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_COMMANDS.lock().unwrap() = vec!["sessions".to_string()];
        let groups = builtin_groups();
        app.input = "se".to_string();
        app.completions = vec!["sessions".to_string()];
        app.comp_idx = 0;
        app.completion_active = true;
        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 100, height: 30 })),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }

        draw(&mut tui, Some(Input::Keyboard(vk::TAB)), &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }

        assert_eq!(app.input, "sessions ", "Tab accepted the completion");
        let cmd = tui.testing_find("cmd");
        assert!(!cmd.is_empty(), "input box rendered");
        assert!(cmd.iter().any(|n| n.focused), "focus stays in the input box");
    }

    /// After the mouse selects a suggestion (focus moves to the item),
    /// pressing Enter to accept it must return focus to the input box.
    #[cfg(debug_assertions)]
    #[test]
    fn enter_on_selected_suggestion_returns_focus_to_input() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 100, height: 30 });
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_COMMANDS.lock().unwrap() = vec!["sessions".to_string()];
        let groups = builtin_groups();
        app.input = "se".to_string();
        app.completions = vec!["sessions".to_string()];
        app.comp_idx = 0;
        app.completion_active = true;
        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 100, height: 30 })),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }

        let item = tui.testing_find("item");
        assert!(!item.is_empty(), "suggestion rendered");
        let center = Point { x: item[0].x + item[0].width / 2, y: item[0].y + item[0].height / 2 };
        let mouse = |state: input::InputMouseState| input::InputMouse {
            state,
            modifiers: kbmod::NONE,
            position: center,
            scroll: Point { x: 0, y: 0 },
            drag: false,
        };
        // Click once to select the item and move focus onto it.
        draw(
            &mut tui,
            Some(Input::Mouse(mouse(input::InputMouseState::Left))),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }
        draw(
            &mut tui,
            Some(Input::Mouse(mouse(input::InputMouseState::None))),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }

        // Enter activates the focused suggestion.
        draw(
            &mut tui,
            Some(Input::Keyboard(vk::RETURN)),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }

        assert_eq!(app.input, "sessions ", "Enter accepted the completion");
        let cmd = tui.testing_find("cmd");
        assert!(!cmd.is_empty(), "input box rendered");
        assert!(
            cmd.iter().any(|n| n.focused),
            "focus returned to the input box after Enter accept"
        );
    }

    /// Inside a dialog, accepting a suggestion by mouse must return focus to
    /// the current form field's editline, not leave it on the suggestion item.
    #[cfg(debug_assertions)]
    #[test]
    fn dialog_mouse_accept_completion_returns_focus_to_dialog_input() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 100, height: 30 });
        let mut app = App::new();
        stub_command_table(&mut app);
        let field = FormField {
            label: "Member:".to_string(),
            required: true,
            secret: false,
            kind: FieldKind::Member,
            flag: String::new(),
            split: false,
        };
        let spec = stub_spec("join_freq", "", vec![field]);
        app.open_form(&spec);
        app.members = vec!["room-a".to_string()];
        let groups = builtin_groups();
        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 100, height: 30 })),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }

        let item = tui.testing_find("item");
        assert!(!item.is_empty(), "suggestion rendered in dialog");
        let center = Point { x: item[0].x + item[0].width / 2, y: item[0].y + item[0].height / 2 };
        let mouse = |state: input::InputMouseState| input::InputMouse {
            state,
            modifiers: kbmod::NONE,
            position: center,
            scroll: Point { x: 0, y: 0 },
            drag: false,
        };

        // First click selects the item; second click activates it.
        for _ in 0..2 {
            draw(
                &mut tui,
                Some(Input::Mouse(mouse(input::InputMouseState::Left))),
                &mut app,
                &STUB_RUN,
                &STUB_DRAIN,
                &groups,
            );
            while tui.needs_settling() {
                draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
            }
            draw(
                &mut tui,
                Some(Input::Mouse(mouse(input::InputMouseState::None))),
                &mut app,
                &STUB_RUN,
                &STUB_DRAIN,
                &groups,
            );
            while tui.needs_settling() {
                draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
            }
        }

        assert_eq!(app.dialog_buffer().unwrap(), "room-a", "completion accepted into field");
        let dlg = tui.testing_find("dlg-input");
        assert!(!dlg.is_empty(), "dialog input rendered");
        assert!(
            dlg.iter().any(|n| n.focused),
            "focus returned to the dialog input after mouse accept"
        );
    }

    /// Pressing Enter on the focused Confirm button must confirm the dialog.
    #[cfg(debug_assertions)]
    #[test]
    fn enter_on_confirm_button_confirms_dialog() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 80, height: 24 });
        let mut app = App::new();
        let groups = builtin_groups();
        app.open_confirm(
            "Really kick alice?".into(),
            vec!["kick".to_string().into(), "alice".to_string().into()],
        );
        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 80, height: 24 })),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }
        assert!(app.dialog.is_some(), "confirm dialog rendered");
        let btn = tui.testing_find("confirm-ok");
        assert!(btn.iter().any(|n| n.focused), "confirm button leaf owns focus");

        draw(
            &mut tui,
            Some(Input::Keyboard(vk::RETURN)),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }
        assert!(app.dialog.is_none(), "Enter activated the Confirm button");
    }

    /// Clicking the Confirm button with the mouse must confirm the dialog.
    #[cfg(debug_assertions)]
    #[test]
    fn mouse_click_on_confirm_button_confirms_dialog() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 80, height: 24 });
        let mut app = App::new();
        let groups = builtin_groups();
        app.open_confirm(
            "Really kick alice?".into(),
            vec!["kick".to_string().into(), "alice".to_string().into()],
        );
        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 80, height: 24 })),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }
        let btn = tui.testing_find("confirm-ok");
        let center = Point { x: btn[0].x + btn[0].width / 2, y: btn[0].y + btn[0].height / 2 };
        let down = input::InputMouse {
            state: input::InputMouseState::Left,
            modifiers: kbmod::NONE,
            position: center,
            scroll: Point { x: 0, y: 0 },
            drag: false,
        };
        draw(&mut tui, Some(Input::Mouse(down)), &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }
        let up = input::InputMouse {
            state: input::InputMouseState::None,
            modifiers: kbmod::NONE,
            position: center,
            scroll: Point { x: 0, y: 0 },
            drag: false,
        };
        draw(&mut tui, Some(Input::Mouse(up)), &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }
        assert!(app.dialog.is_none(), "mouse click activated the Confirm button");
    }

    #[test]
    fn member_completion_excludes_own_nickname() {
        let members = ["alice", "bob", "carol"];
        let candidates: Vec<&str> =
            members.into_iter().filter(|m| member_completion_candidate(m, "", "bob")).collect();
        assert_eq!(candidates, vec!["alice", "carol"]);

        // Prefix filtering still applies alongside the self exclusion.
        let prefixed: Vec<&str> =
            members.into_iter().filter(|m| member_completion_candidate(m, "a", "alice")).collect();
        assert_eq!(prefixed, Vec::<&str>::new());

        // An empty own name excludes nobody.
        let all: Vec<&str> =
            members.into_iter().filter(|m| member_completion_candidate(m, "", "")).collect();
        assert_eq!(all, vec!["alice", "bob", "carol"]);
    }

    /// The View-menu entries for the `ui component` toggles show only the
    /// action that would change something, and use the renamed `ui` command
    /// (#203); the same filter drives the TUI and the GUI menu bars.
    #[test]
    fn view_menu_toggles_follow_the_ui_component_options() {
        let run = |cmd: &str| Action::Run(cmd.split(' ').map(String::from).collect());
        assert!(menu_item_visible(&run("ui component remove sidebar"), true, true, true));
        assert!(!menu_item_visible(&run("ui component add sidebar"), true, true, true));
        assert!(!menu_item_visible(&run("ui component remove sidebar"), false, true, true));
        assert!(menu_item_visible(&run("ui component add sidebar"), false, true, true));
        assert!(menu_item_visible(&run("ui component remove statusbar"), true, true, true));
        assert!(!menu_item_visible(&run("ui component add statusbar"), true, true, true));
        assert!(!menu_item_visible(&run("ui component remove statusbar"), true, false, true));
        assert!(menu_item_visible(&run("ui component add statusbar"), true, false, true));
        assert!(menu_item_visible(&run("ui component remove notification"), true, true, true));
        assert!(!menu_item_visible(&run("ui component add notification"), true, true, true));
        assert!(!menu_item_visible(&run("ui component remove notification"), true, true, false));
        assert!(menu_item_visible(&run("ui component add notification"), true, true, false));
        // The pre-rename command name is not filtered as a toggle any more.
        assert!(menu_item_visible(&run("tui component add sidebar"), true, true, true));
        assert!(menu_item_visible(&run("about"), false, false, true));
    }

    /// #232: Up/Down must activate the completion list without skipping the
    /// first candidate: first Down highlights candidate 0, first Up highlights
    /// the last one, and Tab accepts the highlighted candidate.
    #[cfg(debug_assertions)]
    #[test]
    fn arrow_keys_activate_and_cycle_prompt_completions() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 100, height: 30 });
        let mut app = App::new();
        stub_command_table(&mut app);
        *STUB_COMMANDS.lock().unwrap() =
            vec!["connect".to_string(), "copyright".to_string(), "copy".to_string()];
        let groups = builtin_groups();
        app.input = "co".to_string();
        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 100, height: 30 })),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }
        let n = app.completions.len();
        assert_eq!(n, 3, "candidates: {:?}", app.completions);
        assert!(!app.completion_active, "popup starts inactive");

        let key = |tui: &mut Tui, app: &mut App, code: InputKey| {
            draw(tui, Some(Input::Keyboard(code)), app, &STUB_RUN, &STUB_DRAIN, &groups);
            while tui.needs_settling() {
                draw(tui, None, app, &STUB_RUN, &STUB_DRAIN, &groups);
            }
        };
        key(&mut tui, &mut app, vk::DOWN);
        assert!(app.completion_active, "Down activates the popup");
        assert_eq!(app.comp_idx, 0, "first Down must highlight the first candidate");
        key(&mut tui, &mut app, vk::DOWN);
        assert_eq!(app.comp_idx, 1, "second Down advances");
        key(&mut tui, &mut app, vk::UP);
        assert_eq!(app.comp_idx, 0, "Up walks back");
        key(&mut tui, &mut app, vk::UP);
        assert_eq!(app.comp_idx, n - 1, "Up wraps to the last candidate");
        key(&mut tui, &mut app, vk::DOWN);
        assert_eq!(app.comp_idx, 0, "Down wraps to the first candidate");

        key(&mut tui, &mut app, vk::ESCAPE);
        assert!(!app.completion_active, "Escape closes selection");
        key(&mut tui, &mut app, vk::UP);
        assert!(app.completion_active, "Up reactivates the popup");
        assert_eq!(app.comp_idx, n - 1, "reactivating with Up selects the last candidate");

        // Tab accepts candidate 0 after a fresh first Down (not candidate 1).
        key(&mut tui, &mut app, vk::ESCAPE);
        key(&mut tui, &mut app, vk::DOWN);
        let first = app.completions[0].clone();
        key(&mut tui, &mut app, vk::TAB);
        assert_eq!(app.input, format!("{first} "), "Tab accepts the highlighted first candidate");
    }

    /// #232: arrow keys inside a form field must highlight candidates too.
    #[cfg(debug_assertions)]
    #[test]
    fn arrow_keys_activate_and_cycle_form_completions() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 100, height: 30 });
        let mut app = App::new();
        app.members = vec![
            "alice".to_string().into(),
            "bob".to_string().into(),
            "carol".to_string().into(),
        ];
        let mut field = stub_field(true, false);
        field.label = "Member:".into();
        field.kind = FieldKind::Member;
        app.open_form(&stub_spec("msg", "msg ", vec![field]));
        let groups = builtin_groups();
        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 100, height: 30 })),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }
        assert_eq!(app.completions.len(), 3);
        assert!(!app.completion_active);

        let key = |tui: &mut Tui, app: &mut App, code: InputKey| {
            draw(tui, Some(Input::Keyboard(code)), app, &STUB_RUN, &STUB_DRAIN, &groups);
            while tui.needs_settling() {
                draw(tui, None, app, &STUB_RUN, &STUB_DRAIN, &groups);
            }
        };
        key(&mut tui, &mut app, vk::DOWN);
        assert!(app.completion_active, "Down highlights the form candidate");
        assert_eq!(app.comp_idx, 0, "first Down in a form selects candidate 0");
        let first = app.completions[0].clone();
        key(&mut tui, &mut app, vk::TAB);
        let Some(Dialog::Form(form)) = app.dialog.as_ref() else { panic!("form stays open") };
        assert_eq!(form.values[0], first, "Tab accepts the highlighted first candidate");
    }
