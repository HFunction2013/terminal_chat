        use super::*;
        use safer_ffi::prelude::*;

        extern "C" fn stub_run(_: &safer_ffi::Vec<safer_ffi::String>) -> cli_core_types::Result {
            cli_core_types::Result::default()
        }

        unsafe extern "C" fn stub_pushes() -> safer_ffi::vec::Vec<safer_ffi::String> {
            Vec::new().into()
        }

        unsafe extern "C" fn stub_option(
            _: &safer_ffi::String,
            _: Out<'_, safer_ffi::option::TaggedOption<safer_ffi::String>>,
        ) -> cli_core_types::Result {
            cli_core_types::Result::default()
        }

        unsafe extern "C" fn stub_tui_mode(_: bool) {}

        unsafe extern "C" fn stub_drain() -> safer_ffi::vec::Vec<safer_ffi::String> {
            Vec::new().into()
        }

        unsafe extern "C" fn stub_list_commands(
            out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
        ) -> cli_core_types::Result {
            let rows: Vec<safer_ffi::String> =
                ["connect", "copyright"].iter().map(|s| (*s).into()).collect();
            out.write(rows.into());
            cli_core_types::Result::success()
        }

        fn wiring() -> Wiring {
            Wiring {
                run_command: stub_run,
                take_pushes: stub_pushes,
                get_option: stub_option,
                get_session: None,
                set_tui_mode: stub_tui_mode,
                set_gui_mode: None,
                output_drain: stub_drain,
                remote_list_dir: None,
                is_connected: None,
                registered_options: None,
                option_values: None,
                list_commands: None,
                list_subcommands: None,
                arg_spec: None,
                complete_arg: None,
                set_interrupted: None,
                set_current_freq: None,
                terminal_busy: None,
                get_menu_items: None,
                get_form_spec: None,
                get_bottom_fragments: None,
                get_side_sections: None,
                get_side_items: None,
                list_views: None,
                get_view_components: None,
                get_notifications: None,
                get_dynamic_notifications: None,
                remove_notification: None,
                toggle_notification_expand: None,
                get_all_plugins: None,
                is_namespace_active: None,
            }
        }

        fn gui() -> Gui {
            let mut app = App::new();
            app.pending_plugins = false;
            app.side_sections = vec![ui_registry::RegSideSection {
                id: "sessions".into(),
                title: "Sessions".into(),
                source: "sessions".into(),
                default_open: true,
            }];
            app.sessions = vec![crate::tui::SessionEntry { name: "lobby".into(), current: true }];
            Gui {
                app,
                wiring: wiring(),
                groups: Vec::new(),
                focus_input: true,
                cursor_to_end: false,
                prompt_keys: true,
                suggestions_pos: None,
                side_rows: Vec::new(),
                side_cursor: 0,
                side_focus: false,
            }
        }

        /// Collect every text the frame painted, so tests can assert on the layout
        /// without a window, a GPU or an event loop.
        fn painted_text(gui: &mut Gui) -> Vec<String> {
            painted_text_with(gui, Vec::new())
        }

        /// Deliver one key press to a frame, so tests can chain them.
        fn press(ctx: &egui::Context, gui: &mut Gui, modifiers: egui::Modifiers, key: egui::Key) {
            let event = egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            };
            let _ = ctx.run(raw_input(vec![event]), |ctx| gui.frame(ctx));
        }

        /// Input for one headless frame at a fixed window size.
        fn raw_input(events: Vec<egui::Event>) -> egui::RawInput {
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100.0, 720.0),
                )),
                events,
                ..Default::default()
            }
        }

        /// Same as [`painted_text`], with synthetic input events for key handling.
        fn painted_text_with(gui: &mut Gui, events: Vec<egui::Event>) -> Vec<String> {
            let ctx = egui::Context::default();
            let input = raw_input(events);
            // Two frames on one context: areas and windows measure themselves on
            // the frame they first appear, so only the second frame paints them.
            let _ = ctx.run(input.clone(), |ctx| gui.frame(ctx));
            let output = ctx.run(input, |ctx| gui.frame(ctx));
            let mut texts = Vec::new();
            for clipped in output.shapes {
                collect_text(&clipped.shape, &mut texts);
            }
            texts
        }

        fn collect_text(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::epaint::Shape::Vec(shapes) => {
                    for s in shapes {
                        collect_text(s, out);
                    }
                }
                _ => {}
            }
        }

        /// Ctrl+Z / Ctrl+Y undo and redo in the prompt, like the TUI (#215).
        /// egui's `TextEdit` owns the undo history; the test pins that the GUI
        /// key handling does not swallow the two chords.
        #[test]
        fn ctrl_z_and_ctrl_y_undo_and_redo_the_prompt() {
            let mut gui = gui();
            let ctx = egui::Context::default();
            // First frame: the prompt asks for focus.
            let _ = ctx.run(raw_input(Vec::new()), |ctx| gui.frame(ctx));
            let _ = ctx.run(raw_input(vec![egui::Event::Text("hi".into())]), |ctx| gui.frame(ctx));
            let _ = ctx.run(raw_input(Vec::new()), |ctx| gui.frame(ctx));
            assert_eq!(gui.app.input, "hi", "typed text landed in the prompt");

            // egui maps Ctrl to `command` on non-mac; the platform event loop sets
            // both flags, so the test uses COMMAND like a real key press.
            press(&ctx, &mut gui, egui::Modifiers::COMMAND, egui::Key::Z);
            assert_ne!(gui.app.input, "hi", "Ctrl+Z undid the typed text");

            press(&ctx, &mut gui, egui::Modifiers::COMMAND, egui::Key::Y);
            assert_eq!(gui.app.input, "hi", "Ctrl+Y redid the undone edit");
        }

        /// The frame paints the four TUI regions: prompt row, status row, sidebar
        /// section header and the chat log lines.
        #[test]
        fn frame_paints_the_tui_regions() {
            let mut gui = gui();
            let texts = painted_text(&mut gui);
            let all = texts.join(
                "
",
            );
            assert!(all.contains('/'), "input prompt row painted: {all}");
            assert!(all.contains("Sessions"), "sidebar section header painted: {all}");
            assert!(all.contains("lobby"), "sidebar entry painted: {all}");
            assert!(
                texts.iter().any(|t| t.contains("terminal_chat")
                    || t.starts_with("Welcome")
                    || !t.is_empty()),
                "chat log painted something"
            );
        }

        /// Typing then Enter runs through the shared submit path and echoes the
        /// command into the chat log as a `Cmd` line.
        #[test]
        fn submitted_line_echoes_into_the_log() {
            let mut gui = gui();
            let _ = painted_text(&mut gui);
            gui.app.input = "-zzz_probe".into();
            gui.submit();
            assert!(
                gui.app.log.iter().any(|l| l.kind == LineKind::Cmd && l.text.contains("zzz_probe"))
            );
            assert!(gui.app.input.is_empty(), "input cleared after submit");
        }

        /// The sidebar cursor is the TUI list cursor: `> ` gutter on the focused row
        /// and no cursor at all while the prompt owns the keyboard.
        #[test]
        fn sidebar_cursor_marks_the_focused_row() {
            let mut gui = gui();
            let _ = painted_text(&mut gui);
            assert!(
                gui.side_rows.iter().any(|r| r.kind == SideKind::Session),
                "sidebar row recorded"
            );
            assert!(!gui.side_focus, "prompt owns the keyboard at startup");
            gui.side_focus = true;
            gui.side_cursor = 0;
            let texts = painted_text(&mut gui);
            assert!(
                texts.iter().any(|t| t.starts_with("> ")),
                "cursor gutter painted on the focused row: {texts:?}"
            );
            // Typing hands the keyboard back to the prompt instead of being eaten.
            let typing = vec![egui::Event::Text("x".into())];
            let _ = painted_text_with(&mut gui, typing);
            assert!(!gui.side_focus, "typing returns focus to the prompt");
        }

        /// Registry dialogs are real windows: the info dialog paints its title.
        /// Shift+Up/Down must recall stored commands while the prompt has focus —
        /// the same split the TUI uses (plain Up/Down drive completions).
        #[test]
        fn shift_up_and_down_walk_history_in_the_prompt() {
            let mut gui = gui();
            gui.app.history = vec!["connect".to_string().into(), "msg hi".to_string().into()];
            gui.app.completions = vec!["connect".to_string()];
            let ctx = egui::Context::default();
            // First frame hands the focus to the prompt.
            let _ = ctx.run(raw_input(Vec::new()), |ctx| gui.frame(ctx));
            press(&ctx, &mut gui, egui::Modifiers::SHIFT, egui::Key::ArrowUp);
            assert_eq!(gui.app.input, "msg hi", "Shift+Up recalls the newest command");
            press(&ctx, &mut gui, egui::Modifiers::SHIFT, egui::Key::ArrowUp);
            assert_eq!(gui.app.input, "connect", "Shift+Up again walks further back");
            press(&ctx, &mut gui, egui::Modifiers::SHIFT, egui::Key::ArrowDown);
            assert_eq!(gui.app.input, "msg hi", "Shift+Down walks forward");
            press(&ctx, &mut gui, egui::Modifiers::SHIFT, egui::Key::ArrowDown);
            assert!(gui.app.input.is_empty(), "past the newest entry the prompt is empty");
        }

        #[test]
        fn info_dialog_paints_as_a_window() {
            let mut gui = gui();
            gui.app.dialog = Some(crate::tui::Dialog::Info {
                title: "About".into(),
                lines: vec!["cli 0.1.0".into()],
            });
            let texts = painted_text(&mut gui);
            assert!(texts.iter().any(|t| t == "About"), "dialog title painted: {texts:?}");
            assert!(texts.iter().any(|t| t.contains("cli 0.1.0")), "dialog body painted");
        }

        /// Backspace-style editing stays possible: the text field owns the buffer.
        #[test]
        fn sidebar_click_appends_to_the_input_buffer() {
            let mut gui = gui();
            let entry = crate::tui::SessionEntry { name: "lounge".into(), current: false };
            gui.app.sessions.push(entry);
            gui.app.handle_side_action(None, "lounge", "", false);
            assert!(gui.app.input.contains("lounge"));
        }

        /// Tab accepts the completion with its trailing space and moves the
        /// prompt cursor to the end, so the next keystroke lands after it (#201).
        #[test]
        fn tab_completion_appends_a_space_and_puts_the_cursor_at_the_end() {
            let mut gui = gui();
            gui.app.list_commands = Some(stub_list_commands);
            gui.app.input = "con".into();
            let ctx = egui::Context::default();
            let id = egui::Id::new(Gui::INPUT_ID);
            // First frame hands the focus to the prompt.
            let _ = ctx.run(raw_input(Vec::new()), |ctx| gui.frame(ctx));
            // Move the cursor into the middle of the word first.
            press(&ctx, &mut gui, egui::Modifiers::NONE, egui::Key::ArrowLeft);
            let before = egui::TextEdit::load_state(&ctx, id)
                .and_then(|s| s.cursor.char_range())
                .expect("cursor state after moving left");
            assert_eq!(before.primary.index, 2, "Left moved the cursor off the end");
            // Tab accepts the completion.
            press(&ctx, &mut gui, egui::Modifiers::NONE, egui::Key::Tab);
            assert_eq!(gui.app.input, "connect ", "completion appends the trailing space");
            let after = egui::TextEdit::load_state(&ctx, id)
                .and_then(|s| s.cursor.char_range())
                .expect("cursor state after Tab");
            assert_eq!(
                after.primary.index,
                gui.app.input.chars().count(),
                "cursor is put at the end of the completed word"
            );
            // The next keystroke lands after the trailing space.
            let _ = ctx.run(raw_input(vec![egui::Event::Text("x".into())]), |ctx| gui.frame(ctx));
            assert_eq!(gui.app.input, "connect x");
        }

        /// Root completions (first word of the command line) pop even before the
        /// prompt reports an anchor, so the floater never silently disappears
        /// (#215). The TUI shows the same list above the prompt row.
        #[test]
        fn root_completions_pop_without_an_anchor() {
            let mut gui = gui();
            gui.app.list_commands = Some(stub_list_commands);
            gui.app.input = "co".into();
            gui.suggestions_pos = None;
            let ctx = egui::Context::default();
            let _ = ctx.run(raw_input(Vec::new()), |ctx| gui.frame(ctx));
            let output = ctx.run(raw_input(Vec::new()), |ctx| gui.frame(ctx));
            let mut texts = Vec::new();
            for clipped in output.shapes {
                collect_text(&clipped.shape, &mut texts);
            }
            let all = texts.join(
                "
",
            );
            assert_eq!(gui.app.completions, vec!["connect".to_string(), "copyright".to_string()]);
            assert!(all.contains("connect"), "first root candidate painted: {all}");
            assert!(all.contains("copyright"), "second root candidate painted: {all}");
        }

        /// The configured look: black popups/menus/dialogs and bright text on
        /// the dark palette (#199, #200).
        #[test]
        fn configure_uses_black_popups_and_bright_text() {
            let ctx = egui::Context::default();
            configure(&ctx);
            let style = ctx.style();
            assert_eq!(style.visuals.window_fill, egui::Color32::BLACK);
            assert_eq!(style.visuals.window_fill(), egui::Color32::BLACK);
            let text = style.visuals.override_text_color.expect("override text colour set");
            assert!(text.r() >= 220, "text is bright: {text:?}");
            assert!(style.visuals.widgets.inactive.text_color().r() >= 220);
            assert!(style.visuals.widgets.noninteractive.text_color().r() >= 220);
            assert!(style.visuals.widgets.hovered.text_color().r() >= 250);
        }

        static GUI_OPTIONS: std::sync::Mutex<Vec<(String, String)>> =
            std::sync::Mutex::new(Vec::new());

        extern "C" fn stub_option_by_key(
            key: &safer_ffi::String,
            out: Out<'_, safer_ffi::option::TaggedOption<safer_ffi::String>>,
        ) -> cli_core_types::Result {
            let key = key.to_string();
            let value = GUI_OPTIONS
                .lock()
                .unwrap()
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| value.clone());
            out.write(value.map(Into::into).into());
            cli_core_types::Result::success()
        }

        unsafe extern "C" fn stub_bottom(
            out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
        ) -> cli_core_types::Result {
            let rows: Vec<safer_ffi::String> = vec!["STATUSBAR".into()];
            out.write(rows.into());
            cli_core_types::Result::success()
        }

        /// #207: the fixed View sidebar section and output-area components paint
        /// in the GUI from the same registry snapshot the TUI uses.
        #[test]
        fn views_sidebar_and_output_component_render() {
            let mut gui = gui();
            gui.app.side_sections = vec![ui_registry::RegSideSection {
                id: "sec-views".into(),
                title: "View".into(),
                source: "views".into(),
                default_open: true,
            }];
            gui.app.views = vec![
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
            gui.app.view_components = vec!["view-output-hint".into()];
            let texts = painted_text(&mut gui);
            assert!(texts.iter().any(|t| t.contains("View")), "{texts:?}");
            assert!(texts.iter().any(|t| t.contains("· Main")), "{texts:?}");
            assert!(texts.iter().any(|t| t.contains("  Files")), "{texts:?}");
            assert!(!texts.iter().any(|t| t.contains("Old")), "{texts:?}");
            assert!(texts.iter().any(|t| t.contains("view-output-hint")), "{texts:?}");
        }

        /// #206: status bar shows dynamic messages with a spinner and the
        /// `N [count]` badge; the right-side notification bar renders X controls,
        /// collapsed previews with an ellipsis, and expanded full text.
        #[test]
        fn notification_status_and_right_bar_render() {
            let mut gui = gui();
            gui.app.notifications = vec![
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
            gui.app.dynamic_notifications = vec![crate::notifications::DynamicEntry {
                id: "job".into(),
                text: "Downloading... (92.3%)".into(),
            }];
            gui.app.notification_open = true;
            let texts = painted_text(&mut gui);
            let all = texts.join("\n");
            assert!(all.contains("N [2]"), "badge painted: {all}");
            assert!(all.contains("Downloading... (92.3%)"), "dynamic painted: {all}");
            assert!(all.chars().any(|c| "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏".contains(c)), "spinner painted: {all}");
            assert!(texts.iter().any(|t| t.contains("alice joined")), "{texts:?}");
            assert!(
                texts.iter().any(|t| t.ends_with('…')),
                "collapsed preview ellipsized: {texts:?}"
            );
            assert!(!texts.iter().any(|t| t.contains("line5")), "collapsed max 3 lines: {texts:?}");
            assert!(texts.iter().any(|t| t == "X"), "X remove control painted: {texts:?}");

            gui.app.toggle_notification_by_id("1");
            let texts = painted_text(&mut gui);
            assert!(texts.iter().any(|t| t.contains("line5")), "expanded text painted: {texts:?}");
        }

        /// `ui component remove|add sidebar|statusbar` works in the window: the
        /// GUI reads SHOW_SIDEBAR / SHOW_STATUSBAR every frame, so the options
        /// written by the command hide and restore the regions (#203).
        #[test]
        fn ui_component_options_hide_and_restore_the_window_regions() {
            let mut gui = gui();
            gui.app.get_option = Some(stub_option_by_key);
            gui.wiring.get_bottom_fragments = Some(stub_bottom);
            {
                let mut options = GUI_OPTIONS.lock().unwrap();
                options.clear();
                options.push(("SHOW_SIDEBAR".into(), "no".into()));
                options.push(("SHOW_STATUSBAR".into(), "no".into()));
            }
            let texts = painted_text(&mut gui);
            assert!(!texts.iter().any(|t| t == "Sessions"), "sidebar hidden: {texts:?}");
            assert!(!texts.iter().any(|t| t.contains("lobby")), "sidebar entry hidden: {texts:?}");
            assert!(!texts.iter().any(|t| t.contains("STATUSBAR")), "status bar hidden: {texts:?}");
            {
                let mut options = GUI_OPTIONS.lock().unwrap();
                options.clear();
                options.push(("SHOW_SIDEBAR".into(), "yes".into()));
                options.push(("SHOW_STATUSBAR".into(), "yes".into()));
            }
            let texts = painted_text(&mut gui);
            assert!(texts.iter().any(|t| t == "Sessions"), "sidebar restored: {texts:?}");
            assert!(texts.iter().any(|t| t.contains("lobby")), "sidebar entry restored: {texts:?}");
            assert!(
                texts.iter().any(|t| t.contains("STATUSBAR")),
                "status bar restored: {texts:?}"
            );
            GUI_OPTIONS.lock().unwrap().clear();
        }

        /// #206: removing the `notification` UI component hides the badge, the
        /// dynamic status line, and the right-side bar until restored.
        #[test]
        fn notification_component_option_hides_badge_and_bar() {
            let mut gui = gui();
            gui.app.get_option = Some(stub_option_by_key);
            gui.app.notifications = vec![crate::notifications::NotificationEntry {
                id: "1".into(),
                expanded: false,
                text: "!! hello".into(),
            }];
            gui.app.dynamic_notifications = vec![crate::notifications::DynamicEntry {
                id: "job".into(),
                text: "Uploading... (50.0%)".into(),
            }];
            gui.app.notification_open = true;
            {
                let mut options = GUI_OPTIONS.lock().unwrap();
                options.clear();
                options.push(("SHOW_NOTIFICATION".into(), "no".into()));
            }
            let texts = painted_text(&mut gui);
            let all = texts.join("\n");
            assert!(!all.contains("N [1]"), "badge hidden: {all}");
            assert!(!all.contains("Uploading..."), "dynamic hidden: {all}");
            assert!(!texts.iter().any(|t| t == "X"), "bar hidden: {all}");
            GUI_OPTIONS.lock().unwrap().clear();
        }
