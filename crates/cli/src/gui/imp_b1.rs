    impl Gui {
        const INPUT_ID: &'static str = "tc-input-edit";

        fn submit(&mut self) {
            tui::submit(&mut self.app, &self.wiring.run_command, &self.wiring.output_drain);
            self.focus_input = true;
            self.cursor_to_end = true;
        }

        /// Put the prompt's editing cursor at the end of `self.app.input` (#201).
        ///
        /// egui keeps the cursor in a per-widget state: when `accept_completion`
        /// or a history recall replaces the text from outside, the stale cursor
        /// index would survive, so the next keystroke would land inside the word
        /// (and the trailing space added by completion would end up after it).
        fn sync_cursor_to_end(&mut self, ctx: &egui::Context) {
            let id = egui::Id::new(Self::INPUT_ID);
            let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
            let end = egui::text::CCursor::new(self.app.input.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            egui::TextEdit::store_state(ctx, id, state);
        }

        fn advance_dialog(&mut self) {
            tui::dialog_advance(&mut self.app, &self.wiring.run_command, &self.wiring.output_drain);
            if self.app.dialog.is_none() {
                self.focus_input = true;
            }
        }

        /// Sidebar keyboard mode, mirroring the TUI list cursor: Up/Down move the
        /// `>` row, Enter activates it, Esc and typing hand the keyboard back to
        /// the prompt. The cursor only exists while the sidebar owns the keyboard.
        fn side_keys(&mut self, ctx: &egui::Context) {
            if self.app.dialog.is_some() {
                self.side_focus = false;
                return;
            }
            let input_focused = ctx.memory(|m| m.has_focus(egui::Id::new(Self::INPUT_ID)));
            if input_focused {
                self.side_focus = false;
                return;
            }
            if !self.side_focus {
                return;
            }
            // Typing anywhere goes back to the prompt, exactly like the TUI where the
            // input row is not a focus target that the sidebar can lock out.
            let typing = ctx.input(|i| {
                i.events.iter().any(|e| matches!(e, egui::Event::Text(t) if !t.is_empty()))
            });
            if typing {
                self.side_focus = false;
                self.focus_input = false;
                ctx.memory_mut(|m| m.request_focus(egui::Id::new(Self::INPUT_ID)));
                return;
            }
            let key = |ctx: &egui::Context, modifiers: egui::Modifiers, k: egui::Key| {
                ctx.input_mut(|i| i.consume_key(modifiers, k))
            };
            let rows = self.side_rows.len();
            if rows == 0 {
                return;
            }
            if key(ctx, egui::Modifiers::NONE, egui::Key::ArrowDown) {
                self.side_cursor = (self.side_cursor + 1) % rows;
            }
            if key(ctx, egui::Modifiers::NONE, egui::Key::ArrowUp) {
                self.side_cursor = (self.side_cursor + rows - 1) % rows;
            }
            if key(ctx, egui::Modifiers::NONE, egui::Key::Enter) {
                self.activate_side_row(true);
            }
            if key(ctx, egui::Modifiers::NONE, egui::Key::Escape) {
                self.side_focus = false;
                self.focus_input = true;
            }
        }

        /// Menu bar: one native menu per registered group, one item per action.
        fn menubar(&mut self, ctx: &egui::Context) {
            let mut chosen: Option<Action> = None;
            let show_sidebar = self.app.show_sidebar();
            let show_status = self.app.show_statusbar();
            egui::TopBottomPanel::top("tc-menubar")
                .frame(egui::Frame::default().inner_margin(egui::Margin::symmetric(4, 1)))
                .show(ctx, |ui| {
                    egui::menu::bar(ui, |ui| {
                        for group in &self.groups {
                            let title = if group.accel == '\0' {
                                group.name.clone()
                            } else {
                                format!("{}({})", group.name, group.accel.to_ascii_uppercase())
                            };
                            ui.menu_button(
                                egui::RichText::new(title).color(egui::Color32::WHITE),
                                |ui| {
                                for item in &group.items {
                                    if !tui::menu_item_visible(
                                        &item.action,
                                        show_sidebar,
                                        show_status,
                                        self.app.show_notification(),
                                    ) {
                                        continue;
                                    }
                                    if ui
                                        .button(
                                            egui::RichText::new(&item.label)
                                                .color(egui::Color32::WHITE),
                                        )
                                        .clicked()
                                    {
                                        chosen = Some(item.action.clone());
                                        ui.close_menu();
                                    }
                                }
                            },
                            );
                        }
                    });
                });
            if let Some(action) = chosen {
                tui::run_action(
                    &mut self.app,
                    &self.wiring.run_command,
                    &self.wiring.output_drain,
                    &action,
                );
                // A "prefer command line" form action prefills the prompt.
                self.cursor_to_end = true;
            }
        }

        /// Bottom status row: registered bottom fragments on the left, dynamic
        /// notifications in the remaining middle space with a spinner, and the
        /// `N [count]` button at the right end (#206). Clicking the left part
        /// toggles the timestamp; clicking `N` opens/closes the right message bar.
        fn status_bar(&mut self, ctx: &egui::Context) {
            if !self.app.show_statusbar() {
                return;
            }
            let text = tui::status_text(&self.app.bottom_fragments);
            let show_notification = self.app.show_notification();
            let badge = if show_notification {
                crate::notifications::badge(self.app.notifications.len())
            } else {
                String::new()
            };
            egui::TopBottomPanel::bottom("tc-status")
                .frame(
                    egui::Frame::default()
                        .fill(egui::Color32::from_rgb(0x1c, 0x1c, 0x21))
                        .inner_margin(egui::Margin::symmetric(6, 2)),
                )
                .show(ctx, |ui| {
                    let full_w = ui.available_width();
                    let left_w = 8.0 * format!(" {text}").chars().count() as f32;
                    let badge_w = 8.0 * badge.chars().count() as f32 + 20.0;
                    let dyn_budget = ((full_w - left_w - badge_w) / 8.0).max(4.0) as usize;
                    let dyn_line = if show_notification {
                        crate::notifications::dynamic_status_line(
                            &self.app.dynamic_notifications,
                            dyn_budget,
                            self.app.notification_frame,
                        )
                    } else {
                        String::new()
                    };
                    ui.horizontal(|ui| {
                        // Clickable: toggles the timestamp between human-readable and
                        // raw epoch seconds, same as the TUI status row (#210).
                        let left = ui.add(
                            egui::Label::new(
                                egui::RichText::new(format!(" {text}"))
                                    .monospace()
                                    .color(egui::Color32::from_gray(215)),
                            )
                            .sense(egui::Sense::click()),
                        );
                        if left.clicked() {
                            self.app.pending_side_cmd = Some(vec!["clock".into(), "toggle".into()]);
                        }
                        if !dyn_line.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&dyn_line)
                                        .monospace()
                                        .color(egui::Color32::from_gray(215)),
                                ),
                            );
                        }
                        // The N badge belongs to the far right edge regardless
                        // of how wide the left fragments or dynamic line are.
                        let badge_clicked = ui
                            .with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if !show_notification || badge.is_empty() {
                                        return false;
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&badge)
                                                .monospace()
                                                .color(egui::Color32::from_gray(230)),
                                        )
                                        .sense(egui::Sense::click()),
                                    )
                                    .clicked()
                                },
                            )
                            .inner;
                        if badge_clicked {
                            self.app.toggle_notification_open();
                        }
                    });
                });
        }

        /// `/` prompt row: native single-line text field plus the TUI key bindings.
        fn input_bar(&mut self, ctx: &egui::Context) {
            // Keys are consumed before the text field is built so they never leak
            // into it: Up/Down drive completions, Shift+Up/Down walk history,
            // Tab accepts a completion, Esc closes the floater.
            self.input_keys(ctx);
            if self.cursor_to_end {
                self.cursor_to_end = false;
                self.sync_cursor_to_end(ctx);
            }

            let mut submit = false;
            egui::TopBottomPanel::bottom("tc-input")
                .frame(
                    egui::Frame::default()
                        .fill(egui::Color32::from_rgb(0x12, 0x12, 0x14))
                        .inner_margin(egui::Margin::symmetric(6, 2)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(">")
                                .monospace()
                                .color(egui::Color32::from_gray(200)),
                        );
                        let edit = egui::TextEdit::singleline(&mut self.app.input)
                            .id(egui::Id::new(Self::INPUT_ID))
                            .font(egui::TextStyle::Monospace)
                            .frame(false)
                            .desired_width(f32::INFINITY);
                        let resp = ui.add(edit);
                        if self.focus_input {
                            self.focus_input = false;
                            // Only re-request when the prompt really lost focus.
                            // Re-requesting an already-focused widget replaces its
                            // focus entry with a default `EventFilter`, and then the
                            // next arrow press is read as spatial navigation and moves
                            // focus away — history and completion recalls die on the
                            // second press (#194).
                            if !resp.has_focus() {
                                resp.request_focus();
                            }
                        }
                        // Anchor the completion floater directly above the prompt.
                        self.suggestions_pos = Some(egui::pos2(resp.rect.left(), resp.rect.top()));
                        submit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    });
                });
            if submit {
                self.submit();
            }
        }

        /// Apply the TUI input-row key bindings while the prompt has focus.
        fn input_keys(&mut self, ctx: &egui::Context) {
            if self.app.dialog.is_some() {
                return;
            }
            // Who owns the keyboard: nothing while a dialog, a menu or the sidebar
            // holds it, otherwise the prompt — including on the frames where egui's
            // spatial navigation has just moved the focus ring away from it.
            let id = egui::Id::new(Self::INPUT_ID);
            let (focused, popup) = ctx.memory(|m| (m.has_focus(id), m.any_popup_open()));
            if self.side_focus || popup {
                self.prompt_keys = false;
                return;
            }
            if focused {
                self.prompt_keys = true;
            }
            if !self.prompt_keys {
                // Focus went somewhere we do not track; leave its keys alone.
                return;
            }
            if !focused {
                // An arrow press is also egui's spatial-navigation trigger, which
                // pulls focus off the prompt between frames. Take it back so typing
                // and the next key keep landing in the prompt (#194).
                ctx.memory_mut(|m| m.request_focus(id));
            }
            self.app.refresh_completions();
            let key = |ctx: &egui::Context, modifiers: egui::Modifiers, k: egui::Key| {
                ctx.input_mut(|i| i.consume_key(modifiers, k))
            };
            // Shifted arrows first: `consume_key` matches "logically", so a plain
            // `NONE + ArrowUp` pattern also eats `SHIFT + ArrowUp`, which would make
            // the history branch unreachable (#194).
            if key(ctx, egui::Modifiers::SHIFT, egui::Key::ArrowUp) {
                self.app.history_prev();
                self.focus_input = true;
                self.cursor_to_end = true;
            }
            if key(ctx, egui::Modifiers::SHIFT, egui::Key::ArrowDown) {
                self.app.history_next();
                self.focus_input = true;
                self.cursor_to_end = true;
            }
            if key(ctx, egui::Modifiers::NONE, egui::Key::ArrowUp) {
                self.app.completion_active = true;
                self.app.cycle_completion(-1);
            }
            if key(ctx, egui::Modifiers::NONE, egui::Key::ArrowDown) {
                self.app.completion_active = true;
                self.app.cycle_completion(1);
            }
            if key(ctx, egui::Modifiers::NONE, egui::Key::Tab) && !self.app.completions.is_empty() {
                self.app.accept_completion();
                self.focus_input = true;
                self.cursor_to_end = true;
            }
            if key(ctx, egui::Modifiers::NONE, egui::Key::Escape) {
                self.app.completion_active = false;
            }
        }

        /// Body: 26-cell sidebar on the left, chat log on the right.
        fn body(&mut self, ctx: &egui::Context) {
            if self.app.show_sidebar() {
                let cell = ctx
                    .style()
                    .text_styles
                    .get(&egui::TextStyle::Monospace)
                    .map(|f| f.size * 0.6)
                    .unwrap_or(8.0);
                egui::SidePanel::left("tc-sidebar")
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(
                        egui::Frame::default()
                            .fill(egui::Color32::from_rgb(0x12, 0x12, 0x14))
                            .inner_margin(egui::Margin::symmetric(6, 2)),
                    )
                    .exact_width(sidebar_width(cell) + 12.0)
                    .show(ctx, |ui| {
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                            self.sidebar(ui);
                        });
                    });
            }

            if self.app.show_notification() && self.app.notification_open {
                let cell = ctx
                    .style()
                    .text_styles
                    .get(&egui::TextStyle::Monospace)
                    .map(|f| f.size * 0.6)
                    .unwrap_or(8.0);
                egui::SidePanel::right("tc-notification")
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(
                        egui::Frame::default()
                            .fill(egui::Color32::from_rgb(0x12, 0x12, 0x14))
                            .inner_margin(egui::Margin::symmetric(6, 2)),
                    )
                    .exact_width(34.0 * cell + 12.0)
                    .show(ctx, |ui| {
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                            self.notification_bar(ui);
                        });
                    });
            }

            let mut follow = self.app.follow;
            let mut scrolled_up = false;
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::default()
                        .fill(egui::Color32::from_rgb(0x12, 0x12, 0x14))
                        .inner_margin(egui::Margin::symmetric(6, 2)),
                )
                .show(ctx, |ui| {
                    if !follow && ui.button(crate::tr("gui.follow_latest")).clicked() {
                        follow = true;
                    }
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .stick_to_bottom(follow)
                        .show(ui, |ui| {
                            if ui.ui_contains_pointer() && ui.input(|i| i.raw_scroll_delta.y < -1.0)
                            {
                                scrolled_up = true;
                            }
                            for text in &self.app.view_components {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(text)
                                            .monospace()
                                            .color(line_color(LineKind::System)),
                                    )
                                    .wrap_mode(egui::TextWrapMode::Wrap),
                                );
                            }
                            for line in &self.app.log {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&line.text)
                                            .monospace()
                                            .color(line_color(line.kind)),
                                    )
                                    .wrap_mode(egui::TextWrapMode::Wrap),
                                );
                            }
                        });
                });
            if scrolled_up {
                follow = false;
            }
            self.app.follow = follow;
        }

        /// Right-side notification bar (#206): each entry has an `X` remove
        /// button on the left; collapsed entries show at most 3 lines with an
        /// ellipsis, single click toggles expansion, double click opens the full
        /// message. The whole bar scrolls vertically.
        fn notification_bar(&mut self, ui: &mut egui::Ui) {
            let entries = self.app.notifications.clone();
            if entries.is_empty() {
                ui.label(
                    egui::RichText::new(format!("   {}", crate::tr("tui.none")))
                        .monospace()
                        .color(egui::Color32::from_gray(160)),
                );
                return;
            }
            let width_cells = ((ui.available_width() / 8.0) as usize).saturating_sub(3).max(4);
            for n in &entries {
                ui.horizontal(|ui| {
                    let x = ui.add(
                        egui::Label::new(
                            egui::RichText::new("X")
                                .monospace()
                                .color(egui::Color32::from_gray(230)),
                        )
                        .sense(egui::Sense::click()),
                    );
                    if x.clicked() {
                        self.app.remove_notification_by_id(&n.id);
                    }
                    let (lines, truncated) =
                        crate::notifications::preview_lines(&n.text, n.expanded, width_cells);
                    let body = lines.join("\n");
                    let resp = ui.add(
                        egui::Label::new(
                            egui::RichText::new(body)
                                .monospace()
                                .color(egui::Color32::from_gray(215)),
                        )
                        .sense(egui::Sense::click()),
                    );
                    if resp.double_clicked() {
                        self.app.open_notification_full(&n.text);
                    } else if resp.clicked() && truncated {
                        self.app.toggle_notification_by_id(&n.id);
                    }
                });
                ui.separator();
            }
        }

        /// Registry-driven sidebar: every section header is a collapsible button,
        /// every entry is a clickable row that feeds the shared side actions.
        fn sidebar(&mut self, ui: &mut egui::Ui) {
            let sections = self.app.side_sections.clone();
            for (i, section) in sections.iter().enumerate() {
                let open = *self.app.side_open.get(&section.id).unwrap_or(&section.default_open);
                let glyph = if open { "#" } else { ">" };
                let title = if section.source == "views" {
                    crate::tr("sidebar.view").to_string()
                } else {
                    section.title.clone()
                };
                let resp = Self::side_header(ui, &section.id, &title, glyph);
                if resp.clicked() {
                    self.app.side_open.insert(section.id.clone(), !open);
                }
                if !open {
                    continue;
                }
                let templates: Vec<ui_registry::RegSideItem> = self
                    .app
                    .side_items
                    .iter()
                    .filter(|item| item.section == section.id)
                    .cloned()
                    .collect();
                match section.source.as_str() {
                    "sessions" => self.sidebar_sessions(ui, &templates, i),
                    "members" => self.sidebar_members(ui, &templates, i),
                    "plugins" => self.sidebar_plugins(ui, &templates, i),
                    "views" => self.sidebar_views(ui, i),
                    _ => {
                        painted_row(
                            ui,
                            ("tc-side-other-none", &section.id),
                            &format!("   {}", crate::tr("tui.none")),
                            egui::Color32::from_gray(160),
                            None,
                        );
                    }
                }
            }
        }

        fn sidebar_sessions(
            &mut self,
            ui: &mut egui::Ui,
            templates: &[ui_registry::RegSideItem],
            section: usize,
        ) {
            if self.app.sessions.is_empty() {
                let freq = self
                    .app
                    .current_freq
                    .clone()
                    .unwrap_or_else(|| crate::tr("tui.not_joined").to_string());
                painted_row(
                    ui,
                    ("tc-side-freq", section),
                    &format!("   {freq}"),
                    egui::Color32::from_gray(160),
                    None,
                );
                return;
            }
            let sessions = self.app.sessions.clone();
            for s in &sessions {
                let tpl = tui::find_template(templates, 0, s.current).cloned();
                let (prefix, text) = match &tpl {
                    Some(t) => (t.prefix.clone(), tui::fill_side_label(&t.label, &s.name, "")),
                    None => ("  ".to_string(), s.name.clone()),
                };
                let highlight = s.current && tpl.as_ref().map(|t| t.highlight).unwrap_or(true);
                let row = SideRow {
                    kind: SideKind::Session,
                    name: s.name.clone(),
                    namespace: String::new(),
                    tpl,
                };
                if self.side_row(ui, &format!("{prefix}{text}"), highlight, row) {
                    self.activate_side_row(false);
                }
            }
        }
    }

    impl Gui {
        fn sidebar_members(
            &mut self,
            ui: &mut egui::Ui,
            templates: &[ui_registry::RegSideItem],
            section: usize,
        ) {
            if self.app.members.is_empty() {
                painted_row(
                    ui,
                    ("tc-side-members-none", section),
                    &format!("   {}", crate::tr("tui.none")),
                    egui::Color32::from_gray(160),
                    None,
                );
                return;
            }
            let members = self.app.members.clone();
            for name in &members {
                let tpl = tui::find_template(templates, 0, false).cloned();
                let text = match &tpl {
                    Some(t) => format!("{}{}", t.prefix, tui::fill_side_label(&t.label, name, "")),
                    None => format!("  {name}"),
                };
                let row = SideRow {
                    kind: SideKind::Member,
                    name: name.clone(),
                    namespace: String::new(),
                    tpl,
                };
                if self.side_row(ui, &text, false, row) {
                    self.activate_side_row(false);
                }
            }
        }

    }

