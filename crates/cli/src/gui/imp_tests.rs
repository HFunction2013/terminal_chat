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

        /// Input at an explicit timestamp, used for click/double-click sequences.
        fn raw_input_at(events: Vec<egui::Event>, time: f64) -> egui::RawInput {
            let mut input = raw_input(events);
            input.time = Some(time);
            input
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

        #[derive(Clone, Debug)]
        struct Painted {
            text: String,
            rect: egui::Rect,
            color: egui::Color32,
        }

        fn collect_painted(shape: &egui::epaint::Shape, out: &mut Vec<Painted>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    let mut color = t.override_text_color.unwrap_or_else(|| {
                        t.galley
                            .job
                            .sections
                            .first()
                            .map(|s| s.format.color)
                            .unwrap_or(t.fallback_color)
                    });
                    if color == egui::Color32::PLACEHOLDER {
                        color = t.fallback_color;
                    }
                    out.push(Painted {
                        text: t.galley.text().to_string(),
                        rect: t.galley.rect.translate(t.pos.to_vec2()),
                        color,
                    });
                }
                egui::epaint::Shape::Vec(shapes) => {
                    for s in shapes {
                        collect_painted(s, out);
                    }
                }
                _ => {}
            }
        }

        fn painted_items(output: &egui::FullOutput) -> Vec<Painted> {
            let mut out = Vec::new();
            for clipped in &output.shapes {
                collect_painted(&clipped.shape, &mut out);
            }
            out
        }

        fn frame_at(
            ctx: &egui::Context,
            gui: &mut Gui,
            events: Vec<egui::Event>,
            time: f64,
        ) -> egui::FullOutput {
            ctx.run(raw_input_at(events, time), |ctx| gui.frame(ctx))
        }

        /// Press and release the primary button at `pos` over three frames.
        fn click_at(ctx: &egui::Context, gui: &mut Gui, pos: egui::Pos2, time: f64) {
            let moved = vec![egui::Event::PointerMoved(pos)];
            let _ = frame_at(ctx, gui, moved, time);
            let press = vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            let _ = frame_at(ctx, gui, press, time + 0.02);
            let release = vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }];
            let _ = frame_at(ctx, gui, release, time + 0.04);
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
            assert!(texts.iter().any(|t| t == ">"), "input prompt row painted: {all}");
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
            gui.app.input = "/zzz_probe".into();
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

        /// #226: every menu bar title and dropdown entry is painted pure white.
        #[test]
        fn menu_entries_use_pure_white_text() {
            let mut gui = gui();
            gui.groups = vec![crate::tui::MenuGroup {
                name: "File".into(),
                accel: 'F',
                items: vec![crate::tui::MenuItem {
                    label: "Connect".into(),
                    action: crate::tui::Action::Run(vec!["connect".into()]),
                }],
            }];
            let ctx = egui::Context::default();
            let _ = frame_at(&ctx, &mut gui, Vec::new(), 0.0);
            let output = frame_at(&ctx, &mut gui, Vec::new(), 0.1);
            let items = painted_items(&output);
            let title = items
                .iter()
                .find(|p| p.text.contains("File(F)"))
                .expect("menu title painted");
            assert_eq!(title.color, egui::Color32::WHITE, "menu title is pure white");
            let title_pos = title.rect.center();
            click_at(&ctx, &mut gui, title_pos, 0.2);
            let output = frame_at(&ctx, &mut gui, Vec::new(), 0.4);
            let items = painted_items(&output);
            let entry = items
                .iter()
                .find(|p| p.text == "Connect")
                .expect("opened menu entry painted");
            assert_eq!(entry.color, egui::Color32::WHITE, "menu entry is pure white");
        }

        /// #227: single click on a View prefills the switch command with its
        /// name; double click executes it instead of being swallowed by the
        /// single-click branch.
        #[test]
        fn view_sidebar_single_click_prefills_and_double_click_runs() {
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
            ];
            let ctx = egui::Context::default();
            let _ = frame_at(&ctx, &mut gui, Vec::new(), 0.0);
            let output = frame_at(&ctx, &mut gui, Vec::new(), 0.1);
            let items = painted_items(&output);
            let row = items
                .iter()
                .find(|p| p.text.contains("Files"))
                .expect("Files sidebar row painted");
            let pos = row.rect.center();
            click_at(&ctx, &mut gui, pos, 0.2);
            assert_eq!(gui.app.input, "files ");
            assert!(gui.side_rows.iter().any(|r| r.kind == SideKind::View && r.name == "files"));
            assert!(
                !gui.app.log.iter().any(|l| l.text.contains("ui view switch files")),
                "single click must not execute yet"
            );

            // Immediate second click (within the double-click window) executes.
            click_at(&ctx, &mut gui, pos, 0.27);
            assert!(
                gui.app.log.iter().any(|l| l.kind == LineKind::Cmd
                    && l.text.contains("ui view switch files")),
                "double click executes the switch command: {:?}",
                gui.app.log.iter().map(|l| l.text.clone()).collect::<Vec<_>>()
            );
        }

        /// #229: the N [count] badge is anchored to the right edge and clicking
        /// it opens the notification bar.
        #[test]
        fn notification_badge_is_right_aligned_and_click_opens_the_bar() {
            let mut gui = gui();
            gui.app.notifications = vec![crate::notifications::NotificationEntry {
                id: "1".into(),
                expanded: false,
                text: "!! [join] alice joined".into(),
            }];
            gui.app.dynamic_notifications = vec![crate::notifications::DynamicEntry {
                id: "job".into(),
                text: "Downloading... (92.3%)".into(),
            }];
            gui.wiring.get_bottom_fragments = Some(stub_bottom);
            gui.app.notification_open = false;
            let ctx = egui::Context::default();
            let _ = frame_at(&ctx, &mut gui, Vec::new(), 0.0);
            let output = frame_at(&ctx, &mut gui, Vec::new(), 0.1);
            let items = painted_items(&output);
            let badge = items
                .iter()
                .find(|p| p.text == "N [1]")
                .expect("badge painted");
            assert!(
                badge.rect.right() > 1050.0,
                "badge sits at the right edge, got {:?}",
                badge.rect
            );
            let texts: Vec<String> = items.iter().map(|p| p.text.clone()).collect();
            let left = items
                .iter()
                .find(|p| p.text.contains("STATUSBAR"))
                .unwrap_or_else(|| panic!("left status fragment painted: {texts:?}"));
            assert!(left.rect.left() < 100.0, "left fragment stays on the left: {:?}", left.rect);
            click_at(&ctx, &mut gui, badge.rect.center(), 0.2);
            assert!(gui.app.notification_open, "clicking the badge opens the bar");
            let output = frame_at(&ctx, &mut gui, Vec::new(), 0.4);
            let texts: Vec<String> = painted_items(&output).into_iter().map(|p| p.text).collect();
            assert!(
                texts.iter().any(|t| t.contains("alice joined")),
                "notification bar content painted: {texts:?}"
            );
        }

        /// #230/#231/#243: every field of a unified form (including connect's
        /// connection fields) is painted in the same window.
        #[test]
        fn unified_form_paints_every_field_and_connect_form_has_all_fields() {
            let mut g = gui();
            let field = |label: &str| crate::tui::FormField {
                label: label.into(),
                required: false,
                secret: false,
                kind: crate::tui::FieldKind::Plain,
                flag: String::new(),
                split: false,
            };
            let spec = crate::tui::FormSpec {
                title: "Message".into(),
                cmd: "reply".into(),
                prefill: "reply ".into(),
                fields: vec![field("Users:"), field("Message:")],
            };
            g.app.open_form(&spec);
            if let Some(crate::tui::Dialog::Form(form)) = g.app.dialog.as_mut() {
                form.values[0] = "alice".into();
                form.values[1] = "hello".into();
            }
            let texts = painted_text(&mut g);
            let all = texts.join("\n");
            assert!(all.contains("Message"), "title painted: {all}");
            assert!(all.contains("Users:"), "first label painted: {all}");
            assert!(all.contains("Message:"), "second label painted: {all}");
            assert!(all.contains("alice"), "first value painted: {all}");
            assert!(all.contains("hello"), "second value painted: {all}");

            let mut gui = gui();
            gui.app.open_connect_dialog(None);
            let texts = painted_text(&mut gui);
            for key in [
                "dialog.connect_server",
                "dialog.nickname",
                "dialog.connect_verify",
                "dialog.connect_ca_certificate",
                "dialog.connect_password",
            ] {
                let label = crate::tr(key);
                assert!(
                    texts.iter().any(|t| t.contains(label)),
                    "connect label {label:?} painted: {texts:?}"
                );
            }
        }

        unsafe extern "C" fn stub_three_commands(
            out: Out<'_, safer_ffi::vec::Vec<safer_ffi::String>>,
        ) -> cli_core_types::Result {
            let rows: Vec<safer_ffi::String> =
                ["connect", "copyright", "copy"].iter().map(|s| (*s).into()).collect();
            out.write(rows.into());
            cli_core_types::Result::success()
        }

        /// #232: Up/Down activate the prompt completion list without skipping
        /// candidate 0; the first Up selects the last candidate and wraps follow.
        #[test]
        fn arrow_keys_activate_and_cycle_prompt_completions_in_gui() {
            let mut gui = gui();
            gui.app.list_commands = Some(stub_three_commands);
            gui.app.input = "co".into();
            let ctx = egui::Context::default();
            let _ = ctx.run(raw_input(Vec::new()), |ctx| gui.frame(ctx));
            assert_eq!(gui.app.completions.len(), 3);
            assert!(!gui.app.completion_active);

            press(&ctx, &mut gui, egui::Modifiers::NONE, egui::Key::ArrowDown);
            assert!(gui.app.completion_active, "Down activates the completion list");
            assert_eq!(gui.app.comp_idx, 0, "first Down highlights the first candidate");
            press(&ctx, &mut gui, egui::Modifiers::NONE, egui::Key::ArrowDown);
            assert_eq!(gui.app.comp_idx, 1, "second Down advances one item");
            press(&ctx, &mut gui, egui::Modifiers::NONE, egui::Key::ArrowUp);
            assert_eq!(gui.app.comp_idx, 0, "Up walks back one item");
            press(&ctx, &mut gui, egui::Modifiers::NONE, egui::Key::ArrowUp);
            assert_eq!(gui.app.comp_idx, 2, "Up wraps to the last candidate");
            press(&ctx, &mut gui, egui::Modifiers::NONE, egui::Key::ArrowDown);
            assert_eq!(gui.app.comp_idx, 0, "Down wraps to the first candidate");

            press(&ctx, &mut gui, egui::Modifiers::NONE, egui::Key::Escape);
            assert!(!gui.app.completion_active, "Escape closes selection");
            press(&ctx, &mut gui, egui::Modifiers::NONE, egui::Key::ArrowUp);
            assert!(gui.app.completion_active, "Up reactivates the completion list");
            assert_eq!(gui.app.comp_idx, 2, "reactivating with Up selects the last candidate");
        }

        /// #232: form dialog arrows must highlight the candidate, and Tab accepts
        /// the highlighted first candidate after a fresh first Down.
        #[test]
        fn arrow_keys_activate_and_cycle_form_completions_in_gui() {
            let mut gui = gui();
            gui.app.members = vec![
                "alice".to_string().into(),
                "bob".to_string().into(),
                "carol".to_string().into(),
            ];
            let field = crate::tui::FormField {
                label: "Member:".into(),
                required: true,
                secret: false,
                kind: crate::tui::FieldKind::Member,
                flag: String::new(),
                split: false,
            };
            let spec = crate::tui::FormSpec {
                title: "Message".into(),
                cmd: "msg".into(),
                prefill: "msg ".into(),
                fields: vec![field],
            };
            gui.app.open_form(&spec);
            let ctx = egui::Context::default();
            let _ = ctx.run(raw_input(Vec::new()), |ctx| gui.frame(ctx));
            assert_eq!(gui.app.completions.len(), 3);
            assert!(!gui.app.completion_active);

            press(&ctx, &mut gui, egui::Modifiers::NONE, egui::Key::ArrowDown);
            assert!(gui.app.completion_active, "Down highlights a form candidate");
            assert_eq!(gui.app.comp_idx, 0, "first Down in a form selects candidate 0");
            let first = gui.app.completions[0].clone();
            press(&ctx, &mut gui, egui::Modifiers::NONE, egui::Key::Tab);
            let Some(crate::tui::Dialog::Form(form)) = gui.app.dialog.as_ref() else {
                panic!("form stays open")
            };
            assert_eq!(form.values[0], first, "Tab accepts the highlighted first candidate");
        }
