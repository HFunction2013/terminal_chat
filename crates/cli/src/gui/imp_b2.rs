    impl Gui {
        /// Fixed `View` section: only non-removed Views, a centered dot before the
        /// current one; single/double click switches to that View (#207).
        fn sidebar_views(&mut self, ui: &mut egui::Ui, section: usize) {
            let active: Vec<ui_registry::RegView> =
                self.app.views.iter().filter(|v| !v.removed).cloned().collect();
            if active.is_empty() {
                painted_row(
                    ui,
                    ("tc-side-views-none", section),
                    &format!("   {}", crate::tr("tui.none")),
                    egui::Color32::from_gray(160),
                    None,
                );
                return;
            }
            for v in &active {
                let marker = if v.current { "·" } else { " " };
                let row = SideRow {
                    kind: SideKind::View,
                    name: v.name.clone(),
                    namespace: String::new(),
                    tpl: None,
                };
                if self.side_row(ui, &format!("{marker} {}", v.display_title()), false, row) {
                    self.activate_side_row(false);
                }
            }
        }

        fn sidebar_plugins(
            &mut self,
            ui: &mut egui::Ui,
            templates: &[ui_registry::RegSideItem],
            section: usize,
        ) {
            if self.app.plugins.is_empty() {
                painted_row(
                    ui,
                    ("tc-side-plugins-none", section),
                    &format!("   {}", crate::tr("tui.none")),
                    egui::Color32::from_gray(160),
                    None,
                );
                return;
            }
            let plugins = self.app.plugins.clone();
            for p in &plugins {
                let ns_label =
                    if p.active { format!("{}*", p.namespace) } else { p.namespace.clone() };
                let tpl0 = tui::find_template(templates, 0, false).cloned();
                let primary = match &tpl0 {
                    Some(t) => {
                        format!("{}{}", t.prefix, tui::fill_side_label(&t.label, &p.name, ""))
                    }
                    None => format!("  • {}", p.name),
                };
                let row = SideRow {
                    kind: SideKind::PluginName,
                    name: p.name.clone(),
                    namespace: p.namespace.clone(),
                    tpl: tpl0,
                };
                if self.side_row(ui, &primary, false, row) {
                    self.activate_side_row(false);
                }

                let tpl1 = tui::find_template(templates, 1, false).cloned();
                let secondary = match &tpl1 {
                    Some(t) => {
                        format!("{}{}", t.prefix, tui::fill_side_label(&t.label, "", &ns_label))
                    }
                    None => format!("  : {ns_label}"),
                };
                let row = SideRow {
                    kind: SideKind::PluginNs,
                    name: String::new(),
                    namespace: p.namespace.clone(),
                    tpl: tpl1,
                };
                if self.side_row(ui, &secondary, false, row) {
                    self.activate_side_row(false);
                }
            }
        }

        /// One section header row: title on the left, the `#` / `>` toggle glyph at
        /// the sidebar's inner edge, exactly where `section_header_text` puts it.
        fn side_header(ui: &mut egui::Ui, id: &str, title: &str, glyph: &str) -> egui::Response {
            let width = ui.available_width();
            ui.push_id(("tc-side-header", id), |ui| {
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(width, ROW_HEIGHT), egui::Sense::click());
                row_hover(ui, &resp);
                let font = egui::FontId::monospace(13.0);
                let painter = ui.painter();
                painter.text(
                    egui::pos2(rect.left(), rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    title,
                    font.clone(),
                    egui::Color32::from_gray(225),
                );
                painter.text(
                    egui::pos2(rect.right(), rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    glyph,
                    font,
                    egui::Color32::from_gray(225),
                );
                resp
            })
            .inner
        }

        /// Paint one sidebar entry, remember it for the cursor, and report a single
        /// click. The `> ` gutter mirrors the TUI list cursor, which only appears
        /// while the sidebar owns the keyboard.
        fn side_row(
            &mut self,
            ui: &mut egui::Ui,
            text: &str,
            highlight: bool,
            row: SideRow,
        ) -> bool {
            let idx = self.side_rows.len();
            self.side_rows.push(row);
            let cursor = self.side_focus && self.side_cursor == idx;
            let gutter = if cursor { "> " } else { "  " };
            let color = if highlight {
                egui::Color32::from_rgb(0x3f, 0xa6, 0x4f)
            } else if cursor {
                egui::Color32::from_gray(240)
            } else {
                egui::Color32::from_gray(205)
            };
            let bg = cursor.then_some(egui::Color32::from_rgb(0x24, 0x33, 0x28));
            let resp = painted_row(ui, ("tc-side-row", idx), &format!("{gutter}{text}"), color, bg);
            // Check double click first: egui reports clicked() on the second
            // click of a double click as well, and returning early here used to
            // swallow every double-click action.
            if resp.double_clicked() {
                self.side_cursor = idx;
                self.side_focus = true;
                self.activate_side_row(true);
                return false;
            }
            if resp.clicked() {
                self.side_cursor = idx;
                self.side_focus = true;
                return true;
            }
            false
        }

        /// Run the action bound to the row under the sidebar cursor.
        fn activate_side_row(&mut self, activate: bool) {
            let Some(row) = self.side_rows.get(self.side_cursor) else { return };
            let (name, ns, tpl) = (row.name.clone(), row.namespace.clone(), row.tpl.clone());
            match row.kind {
                SideKind::PluginNs => {
                    self.app.handle_side_action(tpl.as_ref(), "", &ns, activate);
                }
                SideKind::View => {
                    let command = format!("/ui view switch {name}");
                    if activate {
                        self.app.input = command;
                        self.submit();
                    } else {
                        self.app.input = format!("{command} ");
                        self.focus_input = true;
                    }
                }
                _ => self.app.handle_side_action(tpl.as_ref(), &name, "", activate),
            }
            // Sidebar actions append the entry name to the prompt.
            self.cursor_to_end = true;
        }

        /// Completion floater: the TUI's `suggestions` list above the input row.
        fn suggestions(&mut self, ctx: &egui::Context) {
            if self.app.dialog.is_some() || self.app.completions.is_empty() {
                return;
            }
            let cands = self.app.completions.clone();
            let visible = COMPLETION_VIEW.min(cands.len());
            let start = self.app.comp_scroll.min(cands.len().saturating_sub(visible));
            let end = (start + visible).min(cands.len());
            let pos = self
                .suggestions_pos
                .map(|p| egui::pos2(p.x, p.y - (visible as f32) * 20.0 - 8.0))
                .unwrap_or(egui::pos2(16.0, 240.0));

            let mut picked: Option<usize> = None;
            let mut hovered: Option<usize> = None;
            egui::Area::new(egui::Id::new("tc-suggestions"))
                .order(egui::Order::Foreground)
                .fixed_pos(pos)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_min_width(240.0);
                        for (offset, cand) in cands[start..end].iter().enumerate() {
                            let idx = start + offset;
                            let selected = self.app.completion_active && idx == self.app.comp_idx;
                            let marker = if selected { ">" } else { " " };
                            let resp = ui.selectable_label(
                                selected,
                                egui::RichText::new(format!("{marker} {cand}")).monospace(),
                            );
                            if resp.hovered() {
                                hovered = Some(idx);
                            }
                            if resp.clicked() {
                                picked = Some(idx);
                            }
                        }
                    });
                });
            if let Some(idx) = hovered {
                self.app.comp_idx = idx;
            }
            if let Some(idx) = picked {
                self.app.comp_idx = idx;
                self.app.accept_completion();
                self.focus_input = true;
                self.cursor_to_end = true;
            }
        }

        /// Modal dialog: connect form, command form, danger confirmation, info.
        fn dialog(&mut self, ctx: &egui::Context, keys: bool) {
            let Some(kind) = self.app.dialog.as_ref().map(DialogKind::of) else { return };
            if keys {
                self.dialog_keys(ctx, kind);
            }
            if self.app.dialog.is_none() {
                return;
            }
            match kind {
                DialogKind::Info => self.dialog_info(ctx),
                DialogKind::Confirm => self.dialog_confirm(ctx),
                DialogKind::Connect => self.dialog_connect(ctx),
                DialogKind::Form => self.dialog_form(ctx),
            }
        }

        /// Dialog key bindings, mirroring the TUI modal: Enter advances, Esc closes,
        /// Up/Down/Tab drive the field's completion list.
        fn dialog_keys(&mut self, ctx: &egui::Context, kind: DialogKind) {
            self.app.refresh_completions();
            let key = |ctx: &egui::Context, modifiers: egui::Modifiers, k: egui::Key| {
                ctx.input_mut(|i| i.consume_key(modifiers, k))
            };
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
            }
            if key(ctx, egui::Modifiers::NONE, egui::Key::Escape) {
                self.app.dialog = None;
                self.focus_input = true;
                return;
            }
            if key(ctx, egui::Modifiers::NONE, egui::Key::Enter) {
                if kind == DialogKind::Info {
                    self.app.dialog = None;
                    self.focus_input = true;
                } else {
                    self.advance_dialog();
                }
            }
        }

        fn dialog_info(&mut self, ctx: &egui::Context) {
            let Some(Dialog::Info { title, lines }) = self.app.dialog.as_ref() else { return };
            let title = title.clone();
            let lines = lines.clone();
            let mut close = false;
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .default_width(640.0)
                .show(ctx, |ui| {
                    ui.set_min_width(600.0);
                    for line in &lines {
                        // Terminal lines stay whole: the TUI never wraps dialog text.
                        ui.add(
                            egui::Label::new(egui::RichText::new(line).monospace())
                                .wrap_mode(egui::TextWrapMode::Extend),
                        );
                    }
                    if ui.button(crate::tr("dialog.close")).clicked() {
                        close = true;
                    }
                });
            if close {
                self.app.dialog = None;
                self.focus_input = true;
            }
        }

        fn dialog_confirm(&mut self, ctx: &egui::Context) {
            let Some(Dialog::Confirm { message, .. }) = self.app.dialog.as_ref() else { return };
            let message = message.clone();
            let mut confirmed = false;
            let mut cancelled = false;
            egui::Window::new(crate::tr("dialog.confirm"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(egui::RichText::new(message).monospace());
                    ui.label(egui::RichText::new(crate::tr("dialog.confirm_hint")).monospace());
                    ui.horizontal(|ui| {
                        confirmed = ui.button(crate::tr("dialog.confirm")).clicked();
                        cancelled = ui.button(crate::tr("dialog.cancel")).clicked();
                    });
                });
            if confirmed {
                self.advance_dialog();
            } else if cancelled {
                self.app.dialog = None;
                self.focus_input = true;
            }
        }

        fn dialog_connect(&mut self, ctx: &egui::Context) {
            let title = crate::tr("dialog.connect").to_string();
            let server_label = crate::tr("dialog.connect_server").to_string();
            let user_label = crate::tr("dialog.nickname").to_string();
            let mut advance = false;
            let mut cancel = false;
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    let Some(Dialog::Connect { stage, server, username }) =
                        self.app.dialog.as_mut()
                    else {
                        return;
                    };
                    ui.label(egui::RichText::new(&server_label).monospace());
                    match stage {
                        DialogStage::AskServer => {
                            let resp = ui.add(
                                egui::TextEdit::singleline(server)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(320.0),
                            );
                            resp.request_focus();
                        }
                        DialogStage::AskUser => {
                            ui.label(egui::RichText::new(server.as_str()).monospace());
                        }
                    }
                    ui.label(egui::RichText::new(&user_label).monospace());
                    match stage {
                        DialogStage::AskUser => {
                            let resp = ui.add(
                                egui::TextEdit::singleline(username)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(320.0),
                            );
                            resp.request_focus();
                        }
                        DialogStage::AskServer => {
                            ui.label(egui::RichText::new(username.as_str()).monospace());
                        }
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        advance = ui.button(crate::tr("dialog.next")).clicked();
                        cancel = ui.button(crate::tr("dialog.cancel")).clicked();
                    });
                });
            if advance {
                self.advance_dialog();
            } else if cancel {
                self.app.dialog = None;
                self.focus_input = true;
            }
        }

        fn dialog_form(&mut self, ctx: &egui::Context) {
            let title = match self.app.dialog.as_ref() {
                Some(Dialog::Form(form)) => form.spec.title.clone(),
                _ => return,
            };
            let cands = self.app.completions.clone();
            let external_editor = self.app.external_editor;
            let mut advance = false;
            let mut cancel = false;
            let mut picked: Option<usize> = None;
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    let Some(Dialog::Form(form)) = self.app.dialog.as_mut() else { return };
                    let field = &form.spec.fields[form.focus];
                    let label = field.label.clone();
                    let secret = field.secret;
                    let multiline =
                        field.kind == crate::tui::FieldKind::Multiline && !external_editor;
                    let counter = format!("{}/{}", form.focus + 1, form.spec.fields.len());
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(label).monospace());
                        ui.label(egui::RichText::new(counter).monospace().weak());
                    });
                    let resp = if multiline {
                        // #209 D.3: multi-line text carries its own scroll area; Enter
                        // inserts a newline, the Next / Submit button advances.
                        egui::ScrollArea::vertical()
                            .max_height(160.0)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::multiline(&mut form.values[form.focus])
                                        .font(egui::TextStyle::Monospace)
                                        .desired_rows(4)
                                        .desired_width(320.0),
                                )
                            })
                            .inner
                    } else {
                        ui.add(
                            egui::TextEdit::singleline(&mut form.values[form.focus])
                                .font(egui::TextStyle::Monospace)
                                .password(secret)
                                .desired_width(320.0),
                        )
                    };
                    resp.request_focus();
                    if !cands.is_empty() {
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            let visible = COMPLETION_VIEW.min(cands.len());
                            let start =
                                self.app.comp_scroll.min(cands.len().saturating_sub(visible));
                            let end = (start + visible).min(cands.len());
                            for (offset, cand) in cands[start..end].iter().enumerate() {
                                let idx = start + offset;
                                let selected =
                                    self.app.completion_active && idx == self.app.comp_idx;
                                let marker = if selected { ">" } else { " " };
                                if ui
                                    .selectable_label(
                                        selected,
                                        egui::RichText::new(format!("{marker} {cand}")).monospace(),
                                    )
                                    .clicked()
                                {
                                    picked = Some(idx);
                                }
                            }
                        });
                    }
                    ui.add_space(4.0);
                    let last = form.focus + 1 >= form.spec.fields.len();
                    ui.horizontal(|ui| {
                        let next = if last {
                            crate::tr("dialog.submit")
                        } else {
                            crate::tr("dialog.next")
                        };
                        advance = ui.button(next).clicked();
                        cancel = ui.button(crate::tr("dialog.cancel")).clicked();
                    });
                });
            if let Some(idx) = picked {
                self.app.comp_idx = idx;
                self.app.accept_completion();
            } else if advance {
                self.advance_dialog();
            } else if cancel {
                self.app.dialog = None;
                self.focus_input = true;
            }
        }
    }

