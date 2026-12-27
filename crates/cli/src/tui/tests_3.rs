    #[test]
    fn dangerous_command_opens_confirm_without_running() {
        let mut app = App::new();
        app.naked_commands = true;
        app.is_connected = Some(STUB_CONNECTED);
        app.input = "kick alice".into();
        submit(&mut app, &STUB_RUN, &STUB_DRAIN);
        let Some(Dialog::Confirm { message, argv }) = &app.dialog else {
            panic!("expected confirm dialog");
        };
        assert_eq!(argv, &vec!["kick".to_string(), "alice".to_string()]);
        assert!(message.contains("alice"));
        assert!(!has_cmd_line(&app, "kick alice"));
    }

    #[test]
    fn confirm_dialog_runs_original_argv_on_advance() {
        let mut app = App::new();
        app.open_confirm(
            "Really kick alice?".into(),
            vec!["kick".to_string().into(), "alice".to_string().into()],
        );
        dialog_advance(&mut app, &STUB_RUN, &STUB_DRAIN);
        assert!(app.dialog.is_none());
        assert!(has_cmd_line(&app, "kick alice"));
    }

    #[test]
    fn form_dangerous_submit_opens_confirm_not_executed() {
        let mut app = App::new();
        let spec = stub_spec("kick", "", vec![stub_field(true, false)]);
        app.open_form(&spec);
        app.dialog_buffer().unwrap().push_str("alice");
        dialog_advance(&mut app, &STUB_RUN, &STUB_DRAIN);
        let Some(Dialog::Confirm { argv, .. }) = &app.dialog else {
            panic!("expected confirm dialog after kick form");
        };
        assert_eq!(argv, &vec!["kick".to_string(), "alice".to_string()]);
        assert!(!has_cmd_line(&app, "kick alice"));
    }

    #[test]
    fn disband_menu_opens_confirm_when_connected() {
        let mut app = App::new();
        app.is_connected = Some(STUB_CONNECTED);
        run_action(&mut app, &STUB_RUN, &STUB_DRAIN, &Action::Run(vec!["disband".to_string()]));
        let Some(Dialog::Confirm { argv, .. }) = &app.dialog else {
            panic!("expected confirm dialog for disband");
        };
        assert_eq!(argv, &vec!["disband".to_string()]);
        assert!(!has_cmd_line(&app, "disband"));
    }

    #[test]
    fn effective_option_session_overrides_global() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(Some("on"));
        set_global(Some("off"));
        assert_eq!(
            opt_get_effective(Some(&STUB_SESSION), &STUB_GLOBAL, "PREFER_COMMAND_LINE"),
            "on"
        );
        set_session(None);
        set_global(None);
    }

    #[test]
    fn effective_option_falls_back_to_global() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(Some("yes"));
        assert_eq!(opt_get_effective(Some(&STUB_SESSION), &STUB_GLOBAL, "QUIET"), "yes");
        set_global(None);
    }

    #[test]
    fn effective_option_empty_when_unset() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        assert_eq!(opt_get_effective(Some(&STUB_SESSION), &STUB_GLOBAL, "X"), "");
        // 无 session 回调时直接读全局。
        set_global(Some("1"));
        assert_eq!(opt_get_effective(None, &STUB_GLOBAL, "X"), "1");
        set_global(None);
    }

    #[test]
    fn effective_option_empty_session_falls_back_to_global() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        // 会话存了空串不能盖掉全局真值，否则偏好被错误判为关闭。
        set_session(Some(""));
        set_global(Some("on"));
        assert_eq!(
            opt_get_effective(Some(&STUB_SESSION), &STUB_GLOBAL, "PREFER_COMMAND_LINE"),
            "on"
        );
        set_session(None);
        set_global(None);
    }

    #[test]
    fn prefer_cli_truthy_from_effective_value() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(Some("true"));
        set_global(None);
        let value = opt_get_effective(Some(&STUB_SESSION), &STUB_GLOBAL, "PREFER_COMMAND_LINE");
        assert!(is_truthy(&value));
        set_session(None);
    }

    /// Debug harness: drive a real frame through the framework kernel with a synthetic
    /// resize event (no TTY, no real mouse/keyboard), then read the committed tree back.
    #[test]
    fn tui_frame_snapshot_reads_sidebar_without_tty() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);

        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 80, height: 24 });
        let mut app = App::new();
        let groups = builtin_groups();
        app.side_sections = vec![ui_registry::RegSideSection {
            id: "freq".to_string(),
            title: "Session".to_string(),
            default_open: true,
            source: "sessions".to_string(),
        }];
        app.side_items = vec![ui_registry::RegSideItem {
            section: "freq".to_string(),
            prefix: "  ".to_string(),
            label: "{name}".to_string(),
            highlight: false,
            line: 0,
            click: String::new(),
            double_cmd: String::new(),
        }];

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

        let freq = tui.testing_find("freq");
        assert!(
            freq.iter().any(|node| node.text.contains("(not joined)")),
            "sidebar shows the unjoined placeholder: {freq:?}"
        );
        let header = tui.testing_find("sidebar-reg-section");
        assert!(!header.is_empty(), "registry sidebar header rendered");
        assert!(
            header[0].text.contains("Session"),
            "section title from registry: {:?}",
            header[0].text
        );
        assert!(!tui.testing_nodes().is_empty());
    }

    /// #207: fixed `View` sidebar section lists non-removed Views with a centered
    /// dot on the current one; output-area components registered for a View are
    /// painted in the chat area; clicking a View row dispatches `ui view switch`.
    #[test]
    fn views_sidebar_and_output_component_work_headlessly() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        RAN_ARGV.lock().unwrap().clear();

        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 90, height: 24 });
        let mut app = App::new();
        let groups = resolve_groups(None, None);
        app.side_sections = vec![ui_registry::RegSideSection {
            id: "sec-views".to_string(),
            title: "View".to_string(),
            default_open: true,
            source: "views".to_string(),
        }];
        app.views = vec![
            ui_registry::RegView {
                name: "main".into(),
                title: "Main".into(),
                removed: false,
                current: true,
                added: false,
                owner: String::new(),
            },
            ui_registry::RegView {
                name: "files".into(),
                title: "Files".into(),
                removed: false,
                current: false,
                added: false,
                owner: "cli-standard".into(),
            },
            ui_registry::RegView {
                name: "old".into(),
                title: "Old".into(),
                removed: true,
                current: false,
                added: false,
                owner: "cli-standard".into(),
            },
        ];
        app.view_components = vec!["view-output-hint".into()];

        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 90, height: 24 })),
            &mut app,
            &RECORD_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
        }

        assert!(!tui.testing_find("sidebar-views").is_empty(), "views list rendered");
        let all_text: Vec<String> = tui.testing_nodes().into_iter().map(|n| n.text).collect();
        assert!(all_text.iter().any(|t| t.contains("· Main")), "{all_text:?}");
        assert!(all_text.iter().any(|t| t.contains("  Files")), "{all_text:?}");
        assert!(!all_text.iter().any(|t| t.contains("Old")), "removed View hidden: {all_text:?}");
        assert!(
            tui.testing_find("view-component").iter().any(|n| n.text.contains("view-output-hint")),
            "output component painted: {:?}",
            tui.testing_find("view-component")
        );
        assert!(
            resolve_groups(None, None).iter().any(|g| g.name == crate::tr("menu.ui")),
            "fixed UI menu present"
        );

        // Single click on the Files row inserts the registered View name
        // fragment into the prompt without running a command.
        let files_node =
            tui.testing_nodes().into_iter().find(|n| n.text.trim() == "Files").expect("Files row");
        let center = Point {
            x: files_node.x + files_node.width / 2,
            y: files_node.y + files_node.height / 2,
        };
        for state in [input::InputMouseState::Left, input::InputMouseState::None] {
            let mouse = input::InputMouse {
                state,
                modifiers: kbmod::NONE,
                position: center,
                scroll: Point { x: 0, y: 0 },
                drag: false,
            };
            draw(&mut tui, Some(Input::Mouse(mouse)), &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
            while tui.needs_settling() {
                draw(&mut tui, None, &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
            }
        }
        assert_eq!(app.input, "files ");
        assert_eq!(RAN_ARGV.lock().unwrap().last().cloned(), None);

        // A quick second click (double click) executes the switch directly.
        for state in [input::InputMouseState::Left, input::InputMouseState::None] {
            let mouse = input::InputMouse {
                state,
                modifiers: kbmod::NONE,
                position: center,
                scroll: Point { x: 0, y: 0 },
                drag: false,
            };
            draw(&mut tui, Some(Input::Mouse(mouse)), &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
            while tui.needs_settling() {
                draw(&mut tui, None, &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
            }
        }
        assert_eq!(
            RAN_ARGV.lock().unwrap().last().cloned(),
            Some(vec![
                "ui".to_string(),
                "view".to_string(),
                "switch".to_string(),
                "files".to_string()
            ])
        );
    }

    #[test]
    fn notifications_status_bar_and_right_bar_render_headlessly() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 120, height: 24 });
        let mut app = App::new();
        let groups = resolve_groups(None, None);
        app.notifications = vec![
            crate::notifications::NotificationEntry {
                id: "1".into(),
                expanded: false,
                text: "!! [msg] line1\nline2\nline3\nline4\nline5".into(),
            },
            crate::notifications::NotificationEntry {
                id: "2".into(),
                expanded: false,
                text: "!! [join] alice joined".into(),
            },
        ];
        app.dynamic_notifications = vec![crate::notifications::DynamicEntry {
            id: "job".into(),
            text: "Downloading... (92.3%)".into(),
        }];

        let settle = |tui: &mut Tui, app: &mut App| {
            draw(tui, None, app, &RECORD_RUN, &STUB_DRAIN, &groups);
            while tui.needs_settling() {
                draw(tui, None, app, &RECORD_RUN, &STUB_DRAIN, &groups);
            }
        };
        draw(
            &mut tui,
            Some(Input::Resize(Size { width: 120, height: 24 })),
            &mut app,
            &RECORD_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
        }
        let status_nodes = tui.testing_find("status");
        assert!(
            status_nodes.iter().any(|n| n.text.contains("N [2]")),
            "badge painted: {status_nodes:?}"
        );
        assert!(
            status_nodes.iter().any(|n| n.text.contains("Downloading... (92.3%)")),
            "dynamic status painted: {status_nodes:?}"
        );
        assert!(
            status_nodes.iter().any(|n| n.text.contains('⠋')),
            "dynamic status carries spinner glyph: {status_nodes:?}"
        );

        // The badge must be pinned to the far right, not glued to the left text.
        let node = status_nodes
            .iter()
            .find(|n| n.text.contains("N [2]"))
            .expect("status node with badge");
        let badge_at = node.text.find("N [2]").expect("badge position");
        let spaces_before = node.text[..badge_at].chars().rev().take_while(|c| *c == ' ').count();
        assert!(
            spaces_before >= 10,
            "badge must be right-aligned with padding, got {:?}",
            node.text
        );

        // Click the N badge to open the right-side notification bar.
        let center = Point { x: node.x + node.width - 3, y: node.y + node.height / 2 };
        for state in [input::InputMouseState::Left, input::InputMouseState::None] {
            let mouse = input::InputMouse {
                state,
                modifiers: kbmod::NONE,
                position: center,
                scroll: Point { x: 0, y: 0 },
                drag: false,
            };
            draw(&mut tui, Some(Input::Mouse(mouse)), &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
            while tui.needs_settling() {
                draw(&mut tui, None, &mut app, &RECORD_RUN, &STUB_DRAIN, &groups);
            }
        }
        assert!(app.notification_open, "N badge toggled the notification bar open");
        settle(&mut tui, &mut app);
        assert!(!tui.testing_find("notification-bar").is_empty(), "right bar painted");
        let xs = tui.testing_find("notification-remove");
        assert_eq!(xs.len(), 2, "each entry renders an X control: {xs:?}");
        let texts: Vec<String> = tui.testing_nodes().into_iter().map(|n| n.text).collect();
        assert!(texts.iter().any(|t| t.contains("alice joined")), "{texts:?}");
        assert!(texts.iter().any(|t| t.ends_with('…')), "collapsed preview ellipsized: {texts:?}");
        assert!(
            !texts.iter().any(|t| t.contains("line5")),
            "collapsed preview max 3 lines: {texts:?}"
        );

        // Expanding the entry shows all lines.
        app.toggle_notification_by_id("1");
        app.notification_open = true;
        settle(&mut tui, &mut app);
        let texts: Vec<String> = tui.testing_nodes().into_iter().map(|n| n.text).collect();
        assert!(texts.iter().any(|t| t.contains("line5")), "expanded shows full text: {texts:?}");

        // SHOW_NOTIFICATION=no hides both the badge and the right-side bar.
        unsafe extern "C" fn hide_notification(
            key: &safer_ffi::String,
            out: Out<'_, TaggedOption<safer_ffi::String>>,
        ) -> cli_core_types::Result {
            let value = if key.to_string() == "SHOW_NOTIFICATION" { Some("no") } else { None };
            out.write(value.map(|v| safer_ffi::String::from(v)).into());
            cli_core_types::Result::success()
        }
        app.get_option = Some(hide_notification);
        settle(&mut tui, &mut app);
        let texts: Vec<String> = tui.testing_nodes().into_iter().map(|n| n.text).collect();
        assert!(!texts.iter().any(|t| t.contains("N [2]")), "badge hidden: {texts:?}");
        assert!(!texts.iter().any(|t| t.contains("Downloading...")), "dynamic hidden: {texts:?}");
        assert!(tui.testing_find("notification-bar").is_empty(), "bar hidden: {texts:?}");
    }

    #[test]
    fn builtin_ui_menu_uses_registered_forms_when_available() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        STUB_FORM_CMDS.lock().unwrap().clear();
        let groups = resolve_groups(None, Some(&STUB_FORM_SPEC));
        let ui = groups.iter().find(|g| g.name == crate::tr("menu.ui")).expect("UI menu");
        assert_eq!(ui.items.len(), 3);
        assert!(matches!(ui.items[0].action, Action::Run(_)));
        STUB_FORM_CMDS.lock().unwrap().push("ui view switch".to_string());
        let groups = resolve_groups(None, Some(&STUB_FORM_SPEC));
        let ui = groups.iter().find(|g| g.name == crate::tr("menu.ui")).unwrap();
        assert!(matches!(ui.items[0].action, Action::Form(_)));
        STUB_FORM_CMDS.lock().unwrap().clear();
    }

    /// Clicking a sidebar section header toggles it: the glyph switches
    /// between `#` (expanded) and `>` (collapsed), and the section list is
    /// hidden when collapsed. The sidebar has one shared scrollarea.
    #[cfg(debug_assertions)]
    #[test]
    fn sidebar_section_header_collapses_and_expands_on_click() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);

        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 100, height: 30 });
        let mut app = App::new();
        let groups = builtin_groups();
        app.sessions = vec![SessionEntry { name: "1.0".to_string(), current: true }];
        app.members = vec!["alice".to_string(), "bob".to_string()];
        app.side_sections = vec![
            ui_registry::RegSideSection {
                id: "freq".to_string(),
                title: "Session".to_string(),
                default_open: true,
                source: "sessions".to_string(),
            },
            ui_registry::RegSideSection {
                id: "members".to_string(),
                title: "Members".to_string(),
                default_open: true,
                source: "members".to_string(),
            },
        ];
        app.side_items = vec![
            ui_registry::RegSideItem {
                section: "freq".to_string(),
                prefix: "* ".to_string(),
                label: "{name}".to_string(),
                highlight: true,
                line: 0,
                click: String::new(),
                double_cmd: String::new(),
            },
            ui_registry::RegSideItem {
                section: "freq".to_string(),
                prefix: "  ".to_string(),
                label: "{name}".to_string(),
                highlight: false,
                line: 0,
                click: String::new(),
                double_cmd: String::new(),
            },
            ui_registry::RegSideItem {
                section: "members".to_string(),
                prefix: " • ".to_string(),
                label: "{name}".to_string(),
                highlight: false,
                line: 0,
                click: String::new(),
                double_cmd: String::new(),
            },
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

        // One shared scrollarea wraps the whole sidebar.
        assert!(!tui.testing_find("sidebar-scroll").is_empty());

        let click_at =
            |tui: &mut Tui, app: &mut App, center: Point, state: input::InputMouseState| {
                let mouse = input::InputMouse {
                    state,
                    modifiers: kbmod::NONE,
                    position: center,
                    scroll: Point { x: 0, y: 0 },
                    drag: false,
                };
                draw(tui, Some(Input::Mouse(mouse)), app, &STUB_RUN, &STUB_DRAIN, &groups);
                while tui.needs_settling() {
                    draw(tui, None, app, &STUB_RUN, &STUB_DRAIN, &groups);
                }
            };
        let row_center = |node: &edit_tui::tui::NodeSnapshot| Point {
            x: node.x + node.width / 2,
            y: node.y + node.height / 2,
        };
        let header_of = |tui: &Tui, title: &str| -> edit_tui::tui::NodeSnapshot {
            tui.testing_find("sidebar-reg-section")
                .into_iter()
                .find(|n| n.text.contains(title))
                .expect(title)
        };

        // Default: both sections expanded, glyph `#`, lists rendered.
        let sec_freq = header_of(&tui, "Session");
        assert!(sec_freq.text.contains('#'), "session header expanded: {:?}", sec_freq.text);
        assert!(
            sec_freq.width >= 20,
            "header row stretches across the sidebar: width {}",
            sec_freq.width
        );
        assert!(!tui.testing_find("sidebar-sessions").is_empty(), "session list shown");
        assert!(!tui.testing_find("sidebar-members").is_empty(), "member list shown");

        // Click the Session header row to collapse it.
        let center = row_center(&sec_freq);
        click_at(&mut tui, &mut app, center, input::InputMouseState::Left);
        click_at(&mut tui, &mut app, center, input::InputMouseState::None);

        let sec_freq = header_of(&tui, "Session");
        assert!(sec_freq.text.contains('>'), "session header collapsed: {:?}", sec_freq.text);
        assert!(
            tui.testing_find("sidebar-sessions").is_empty(),
            "session list hidden after collapse"
        );
        // Members section is untouched and still expanded.
        assert!(!tui.testing_find("sidebar-members").is_empty(), "member list still shown");

        // Click again to re-expand.
        let center = row_center(&sec_freq);
        click_at(&mut tui, &mut app, center, input::InputMouseState::Left);
        click_at(&mut tui, &mut app, center, input::InputMouseState::None);

        let sec_freq = header_of(&tui, "Session");
        assert!(sec_freq.text.contains('#'), "session header re-expanded: {:?}", sec_freq.text);
        assert!(!tui.testing_find("sidebar-sessions").is_empty(), "session list restored");

        // The Members header toggles independently.
        let sec_members = header_of(&tui, "Members");
        let center = row_center(&sec_members);
        click_at(&mut tui, &mut app, center, input::InputMouseState::Left);
        click_at(&mut tui, &mut app, center, input::InputMouseState::None);

        let sec_members = header_of(&tui, "Members");
        assert!(sec_members.text.contains('>'), "members header collapsed: {:?}", sec_members.text);
        assert!(
            tui.testing_find("sidebar-members").is_empty(),
            "member list hidden after collapse"
        );
        assert!(!tui.testing_find("sidebar-sessions").is_empty(), "session list still shown");
    }

    /// Registry-driven sidebar: registered section shells render in registration
    /// order and dispatch to the host snapshot by `source`; clicking the header
    /// toggles that section's independent open state.
    #[cfg(debug_assertions)]
    #[test]
    fn registry_sidebar_renders_sections_and_dispatches_snapshot() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);

        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 100, height: 30 });
        let mut app = App::new();
        let groups = builtin_groups();
        app.side_sections = vec![ui_registry::RegSideSection {
            id: "members".to_string(),
            title: "Members".to_string(),
            default_open: true,
            source: "members".to_string(),
        }];
        app.side_items = vec![ui_registry::RegSideItem {
            section: "members".to_string(),
            prefix: " • ".to_string(),
            label: "{name}".to_string(),
            highlight: false,
            line: 0,
            click: String::new(),
            double_cmd: String::new(),
        }];
        app.members = vec!["alice".to_string()];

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

        let header = tui.testing_find("sidebar-reg-section");
        assert!(!header.is_empty(), "registry section header rendered");
        assert!(
            header[0].text.contains("Members"),
            "section title from registry: {:?}",
            header[0].text
        );
        let members = tui.testing_find("sidebar-members");
        assert!(!members.is_empty(), "members snapshot dispatched to registry section");
        let nodes = tui.testing_nodes();
        assert!(
            nodes.iter().any(|node| node.text.contains("alice")),
            "member name backfilled from snapshot: {members:?}"
        );

        // Legacy hardcoded sections are not rendered while the registry is non-empty.
        assert!(
            tui.testing_find("sec-freq").is_empty(),
            "legacy session section suppressed by registry path"
        );

        // Clicking the registry header collapses its own section.
        let center =
            Point { x: header[0].x + header[0].width / 2, y: header[0].y + header[0].height / 2 };
        let mouse = |state: input::InputMouseState| input::InputMouse {
            state,
            modifiers: kbmod::NONE,
            position: center,
            scroll: Point { x: 0, y: 0 },
            drag: false,
        };
        draw(
            &mut tui,
            Some(Input::Mouse(mouse(input::InputMouseState::Left))),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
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
        assert!(
            tui.testing_find("sidebar-members").is_empty(),
            "registry section snapshot hidden after collapse"
        );
    }

    /// The Info dialog's Close button owns the focus, sizes to its label (no full-row
    /// reverse highlight), and is centered under the body text.
    #[cfg(debug_assertions)]
    #[test]
    fn info_dialog_button_is_centered_and_focused() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 80, height: 24 });
        let mut app = App::new();
        let groups = builtin_groups();
        app.open_info("Info".into(), vec!["hello world".to_string().into()]);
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

        let buttons = tui.testing_find("info-close");
        let button = buttons.iter().find(|n| n.text == "[Close]").expect("button label leaf");
        assert!(button.focused, "button leaf owns focus, not the parent row");
        assert_eq!(
            button.width,
            "[Close]".chars().count() as CoordType,
            "highlight covers only the label width"
        );
        let contents: Vec<_> = tui.testing_find("content");
        let content = contents.last().expect("dialog content");
        let expected_x = content.x + (content.width - button.width) / 2;
        assert_eq!(button.x, expected_x, "button centered horizontally");
    }

    /// Pressing Enter on the focused Info Close button must close the dialog.
    #[cfg(debug_assertions)]
    #[test]
    fn enter_on_info_button_closes_dialog() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);
        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 80, height: 24 });
        let mut app = App::new();
        let groups = builtin_groups();
        app.open_info("Info".into(), vec!["hello world".to_string().into()]);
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
        assert!(app.dialog.is_some(), "dialog rendered");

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
        assert!(app.dialog.is_none(), "Enter activated the Close button");
    }

    /// Open a confirm dialog, pump Esc straight through the kernel, then read the
    /// node tree back to assert the dialog is gone — no TTY, no real keyboard.
    #[test]
    fn esc_through_kernel_closes_confirm_dialog() {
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
        assert!(!tui.testing_find("confirm-dialog").is_empty(), "dialog rendered");

        draw(
            &mut tui,
            Some(Input::Keyboard(vk::ESCAPE)),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }
        assert!(app.dialog.is_none(), "Esc closed the dialog");
        assert!(tui.testing_find("confirm-dialog").is_empty(), "dialog node gone from the tree");
    }

    /// Type printable text through the kernel and read it back from the input buffer.
    #[test]
    fn typed_text_lands_in_input_buffer() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);

        let mut tui = Tui::new().unwrap();
        tui.set_size(Size { width: 80, height: 24 });
        let mut app = App::new();
        let groups = builtin_groups();

        // First frame establishes the tree (and focus) so the editline has a
        // previous-node cache; input is only dispatched from the second frame on.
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

        draw(&mut tui, Some(Input::Text("hi")), &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }
        assert_eq!(app.input, "hi");
    }

    /// Ctrl+Z undoes the last edit in the prompt and Ctrl+Y redoes it (#215).
    /// Both are edit-tui built-ins; the test pins that the TUI keeps handing
    /// them to the buffer instead of swallowing them in `draw()`.
    #[test]
    fn ctrl_z_and_ctrl_y_undo_and_redo_the_input() {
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

        draw(&mut tui, Some(Input::Text("hi")), &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }
        assert_eq!(app.input, "hi");

        draw(
            &mut tui,
            Some(Input::Keyboard(vk::Z | kbmod::CTRL)),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }
        assert_ne!(app.input, "hi", "Ctrl+Z must undo the typed text");

        draw(
            &mut tui,
            Some(Input::Keyboard(vk::Y | kbmod::CTRL)),
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &groups,
        );
        while tui.needs_settling() {
            draw(&mut tui, None, &mut app, &STUB_RUN, &STUB_DRAIN, &groups);
        }
        assert_eq!(app.input, "hi", "Ctrl+Y must redo the undone edit");
    }

    #[test]
    fn command_dispatched_to_worker_runs_off_ui_thread() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);

        let mut app = App::new();
        app.worker = Some(CommandWorker::spawn(STUB_RUN));
        let worker = app.worker.clone().unwrap();

        run_argv(
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &["sleep".to_string(), "1ms".to_string()],
            false,
            false,
        );
        // 命令回显行先落到聊天记录（UI 线程不等待执行完成）。
        assert!(app.log.iter().any(|l| l.text.starts_with("tc> sleep")));

        // 轮询 worker 结果槽：命令在后台线程执行完毕后结果回流。结果槽被写入
        // 即证明 worker 线程确实执行了命令（闭包在 FFI 返回后才写槽）。
        let mut done = None;
        for _ in 0..50 {
            done = worker.take_result();
            if done.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(done.is_some(), "worker result never arrived");
        assert!(!worker.is_running());
    }

    #[test]
    fn silent_background_job_keeps_marker_after_completion() {
        let _guard = OPT_TEST_LOCK.lock().unwrap();
        set_session(None);
        set_global(None);

        let mut app = App::new();
        app.worker = Some(CommandWorker::spawn(STUB_RUN));
        let worker = app.worker.clone().unwrap();

        // 后台回填作业按静默投递；静默标记跟随该作业写入 worker 原子。
        run_argv(
            &mut app,
            &STUB_RUN,
            &STUB_DRAIN,
            &["plugin".to_string(), "list".to_string()],
            true,
            false,
        );
        assert!(worker.is_silent(), "background refresh must be marked silent");

        // 等待作业完成；完成回调不得把静默标记复位为非静默，残留输出仍属该静默作业。
        let mut done = None;
        for _ in 0..50 {
            done = worker.take_result();
            if done.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(done.is_some(), "worker result never arrived");
        assert!(worker.is_silent(), "silent marker must survive job completion");

        // 残留行回流：静默作业的输出只进回填缓冲，不进输出区日志。
        app.drain_background("  cli-standard (command: std)", worker.is_silent());
        assert!(
            !app.log.iter().any(|l| l.text.contains("cli-standard")),
            "background refresh output must not echo to the output log"
        );
        assert!(app.worker_output.contains("cli-standard"));

        // 下一条主动命令投递后，静默标记被覆盖为非静默。
        run_argv(&mut app, &STUB_RUN, &STUB_DRAIN, &["connect".to_string()], false, false);
        assert!(!worker.is_silent(), "typed command must reset non-silent");
    }

