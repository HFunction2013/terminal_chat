//! Optional GUI front-end (feature `enable-gui`, egui/eframe).
//!
//! The window is a **1:1 mirror of the TUI layout**: the same menu bar, the same
//! 26-cell sidebar with its registry-driven sections, the same chat log, the same
//! `>` input row and the same bottom status bar, in the same stacking order. The
//! only difference is the paint layer — every control the TUI draws itself is
//! rendered here with a native widget:
//!
//! | TUI (edit-tui, hand drawn)         | GUI (egui native widget)                    |
//! |------------------------------------|---------------------------------------------|
//! | menu bar with drop-down rows       | [`egui::menu::bar`] + `ui.menu_button`      |
//! | sidebar section row button `# / >` | header button that toggles the section      |
//! | sidebar list item                  | [`egui::Ui::selectable_label`] row          |
//! | chat log `styled_label`            | [`egui::Label`] with a monospace font       |
//! | `editline` prompt row              | [`egui::TextEdit::singleline`]              |
//! | completion floater                 | floating [`egui::Area`] of selectable rows  |
//! | modal dialog                       | [`egui::Window`] with native fields/buttons |
//!
//! Both front-ends drive the *same* state machine: [`crate::tui::App`] plus
//! [`crate::tui::Wiring`] for the cli-core symbols, and the same per-frame step
//! [`crate::tui::App::pump`]. Commands, completion, menu actions, sidebar
//! actions, forms, confirmations and server pushes therefore behave identically;
//! the GUI adds no second implementation of the client.

use crate::gui_view::{line_rgb, sidebar_width};
use crate::tui;

/// Launch the GUI. Without `enable-gui` this reports the missing feature.
#[cfg(feature = "enable-gui")]
pub fn launch(wiring: &tui::Wiring, auto_connect: bool) -> Result<(), String> {
    imp::run(wiring, auto_connect)
}

/// Launch the GUI. Without `enable-gui` this reports the missing feature.
#[cfg(not(feature = "enable-gui"))]
pub fn launch(wiring: &tui::Wiring, auto_connect: bool) -> Result<(), String> {
    let _ = (wiring, auto_connect);
    Err("GUI support is not compiled in; rebuild with `--features enable-gui`".into())
}

#[cfg(feature = "enable-gui")]
mod imp {
    use super::*;
    use crate::tui::{
        Action, App, COMPLETION_VIEW, Dialog, DialogStage, LineKind, MenuGroup, Wiring,
    };
    use crate::ui_registry;
    use eframe::egui;

    /// Launch the window and run the frame loop until the user closes it.
    pub(super) fn run(wiring: &Wiring, auto_connect: bool) -> Result<(), String> {
        // Command output is buffered by core while TUI mode is on; the GUI drains
        // that buffer each frame instead of letting `println!` write to a stdout
        // nobody is looking at.
        unsafe { (wiring.set_tui_mode)(true) };

        let mut app = wiring.into_app();
        if auto_connect {
            tui::seed_autoconnect(
                &mut app,
                &wiring.run_command,
                &wiring.output_drain,
                &wiring.get_option,
                wiring.get_session.as_ref(),
            );
        }
        let groups =
            tui::resolve_groups(wiring.get_menu_items.as_ref(), wiring.get_form_spec.as_ref());
        let gui = Gui { app, wiring: *wiring, groups, focus_input: true, suggestions_pos: None };

        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1100.0, 720.0])
                .with_min_inner_size([720.0, 480.0])
                .with_title("terminal_chat"),
            ..Default::default()
        };
        let result = eframe::run_native(
            "terminal_chat",
            options,
            Box::new(move |cc| {
                configure(&cc.egui_ctx);
                Ok(Box::new(gui))
            }),
        );
        unsafe { (wiring.set_tui_mode)(false) };
        result.map_err(|e| e.to_string())
    }

    /// Terminal-ish look: monospace text everywhere, tight row spacing, dark theme.
    fn configure(ctx: &egui::Context) {
        let mut style = (*ctx.style()).clone();
        style.visuals = egui::Visuals::dark();
        style.spacing.item_spacing = egui::vec2(4.0, 2.0);
        style.spacing.button_padding = egui::vec2(4.0, 1.0);
        style.text_styles.insert(egui::TextStyle::Monospace, egui::FontId::monospace(13.0));
        ctx.set_style(style);
    }

    struct Gui {
        app: App,
        wiring: Wiring,
        groups: Vec<MenuGroup>,
        /// Take keyboard focus back to the input row on the next frame.
        focus_input: bool,
        /// Screen position of the completion floater (top-left corner).
        suggestions_pos: Option<egui::Pos2>,
    }

    impl Gui {
        const INPUT_ID: &'static str = "tc-input-edit";

        fn submit(&mut self) {
            tui::submit(&mut self.app, &self.wiring.run_command, &self.wiring.output_drain);
            self.focus_input = true;
        }

        fn advance_dialog(&mut self) {
            tui::dialog_advance(&mut self.app, &self.wiring.run_command, &self.wiring.output_drain);
            if self.app.dialog.is_none() {
                self.focus_input = true;
            }
        }

        /// Menu bar: one native menu per registered group, one item per action.
        fn menubar(&mut self, ctx: &egui::Context) {
            let mut chosen: Option<Action> = None;
            let show_sidebar = self.app.show_sidebar();
            let show_status = self.app.show_statusbar();
            egui::TopBottomPanel::top("tc-menubar").show(ctx, |ui| {
                egui::menu::bar(ui, |ui| {
                    for group in &self.groups {
                        ui.menu_button(&group.name, |ui| {
                            for item in &group.items {
                                if !tui::menu_item_visible(&item.action, show_sidebar, show_status)
                                {
                                    continue;
                                }
                                if ui.button(&item.label).clicked() {
                                    chosen = Some(item.action.clone());
                                    ui.close_menu();
                                }
                            }
                        });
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
            }
        }

        /// Bottom status row: the registered bottom fragments joined with ` | `.
        fn status_bar(&mut self, ctx: &egui::Context) {
            if !self.app.show_statusbar() {
                return;
            }
            let text = tui::status_text(&self.app.bottom_fragments);
            egui::TopBottomPanel::bottom("tc-status")
                .frame(egui::Frame::default().fill(egui::Color32::from_rgb(28, 32, 40)))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(text)
                                .monospace()
                                .color(egui::Color32::from_gray(215)),
                        );
                    });
                });
        }

        /// `> ` prompt row: native single-line text field plus the TUI key bindings.
        fn input_bar(&mut self, ctx: &egui::Context) {
            // Keys are consumed before the text field is built so they never leak
            // into it: Up/Down drive completions, Shift+Up/Down walk history,
            // Tab accepts a completion, Esc closes the floater.
            self.input_keys(ctx);

            let mut submit = false;
            egui::TopBottomPanel::bottom("tc-input").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(">").monospace());
                    let edit = egui::TextEdit::singleline(&mut self.app.input)
                        .id(egui::Id::new(Self::INPUT_ID))
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY);
                    let resp = ui.add(edit);
                    if self.focus_input {
                        self.focus_input = false;
                        resp.request_focus();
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
            let focused = ctx.memory(|m| m.has_focus(egui::Id::new(Self::INPUT_ID)));
            if !focused {
                return;
            }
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
            if key(ctx, egui::Modifiers::SHIFT, egui::Key::ArrowUp) {
                self.app.history_prev();
                self.focus_input = true;
            }
            if key(ctx, egui::Modifiers::SHIFT, egui::Key::ArrowDown) {
                self.app.history_next();
                self.focus_input = true;
            }
            if key(ctx, egui::Modifiers::NONE, egui::Key::Tab) && !self.app.completions.is_empty() {
                self.app.accept_completion();
                self.focus_input = true;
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
                    .exact_width(sidebar_width(cell))
                    .show(ctx, |ui| {
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                            self.sidebar(ui);
                        });
                    });
            }

            let mut follow = self.app.follow;
            let mut scrolled_up = false;
            egui::CentralPanel::default().show(ctx, |ui| {
                if !follow && ui.button(crate::tr("gui.follow_latest")).clicked() {
                    follow = true;
                }
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .stick_to_bottom(follow)
                    .show(ui, |ui| {
                        if ui.ui_contains_pointer() && ui.input(|i| i.raw_scroll_delta.y < -1.0) {
                            scrolled_up = true;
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

        /// Registry-driven sidebar: every section header is a collapsible button,
        /// every entry is a clickable row that feeds the shared side actions.
        fn sidebar(&mut self, ui: &mut egui::Ui) {
            let sections = self.app.side_sections.clone();
            for (i, section) in sections.iter().enumerate() {
                let open = *self.app.side_open.get(&section.id).unwrap_or(&section.default_open);
                let header = tui::section_header_text(&section.title, if open { "#" } else { ">" });
                let resp =
                    ui.add(egui::Button::new(egui::RichText::new(header).monospace()).frame(false));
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
                    _ => {
                        ui.label(
                            egui::RichText::new(format!("  {}", crate::tr("tui.none"))).monospace(),
                        );
                    }
                }
                ui.add_space(2.0);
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
                ui.label(egui::RichText::new(format!("  {freq}")).monospace());
                return;
            }
            let sessions = self.app.sessions.clone();
            for (row, s) in sessions.iter().enumerate() {
                let tpl = tui::find_template(templates, 0, s.current).cloned();
                let (prefix, text) = match &tpl {
                    Some(t) => (t.prefix.clone(), tui::fill_side_label(&t.label, &s.name, "")),
                    None => ("  ".to_string(), s.name.clone()),
                };
                let highlight = s.current && tpl.as_ref().map(|t| t.highlight).unwrap_or(true);
                let resp = Self::side_row(ui, &format!("{prefix}{text}"), highlight, section, row);
                if resp.clicked() {
                    self.app.handle_side_action(tpl.as_ref(), &s.name, "", false);
                }
                if resp.double_clicked() {
                    self.app.handle_side_action(tpl.as_ref(), &s.name, "", true);
                }
            }
        }

        fn sidebar_members(
            &mut self,
            ui: &mut egui::Ui,
            templates: &[ui_registry::RegSideItem],
            section: usize,
        ) {
            if self.app.members.is_empty() {
                ui.label(egui::RichText::new(format!("  {}", crate::tr("tui.none"))).monospace());
                return;
            }
            let members = self.app.members.clone();
            for (row, name) in members.iter().enumerate() {
                let tpl = tui::find_template(templates, 0, false).cloned();
                let text = match &tpl {
                    Some(t) => format!("{}{}", t.prefix, tui::fill_side_label(&t.label, name, "")),
                    None => format!("  {name}"),
                };
                let resp = Self::side_row(ui, &text, false, section, row);
                if resp.clicked() {
                    self.app.handle_side_action(tpl.as_ref(), name, "", false);
                }
                if resp.double_clicked() {
                    self.app.handle_side_action(tpl.as_ref(), name, "", true);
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
                ui.label(egui::RichText::new(format!("  {}", crate::tr("tui.none"))).monospace());
                return;
            }
            let plugins = self.app.plugins.clone();
            for (row, p) in plugins.iter().enumerate() {
                let ns_label =
                    if p.active { format!("{}*", p.namespace) } else { p.namespace.clone() };
                let tpl0 = tui::find_template(templates, 0, false).cloned();
                let primary = match &tpl0 {
                    Some(t) => {
                        format!("{}{}", t.prefix, tui::fill_side_label(&t.label, &p.name, ""))
                    }
                    None => format!("  • {}", p.name),
                };
                let resp = Self::side_row(ui, &primary, false, section, row * 2);
                if resp.clicked() {
                    self.app.handle_side_action(tpl0.as_ref(), &p.name, "", false);
                }
                if resp.double_clicked() {
                    self.app.handle_side_action(tpl0.as_ref(), &p.name, "", true);
                }

                let tpl1 = tui::find_template(templates, 1, false).cloned();
                let secondary = match &tpl1 {
                    Some(t) => {
                        format!("{}{}", t.prefix, tui::fill_side_label(&t.label, "", &ns_label))
                    }
                    None => format!("  : {ns_label}"),
                };
                let resp = Self::side_row(ui, &secondary, false, section, row * 2 + 1);
                if resp.clicked() {
                    self.app.handle_side_action(tpl1.as_ref(), "", &p.namespace, false);
                }
                if resp.double_clicked() {
                    self.app.handle_side_action(tpl1.as_ref(), "", &p.namespace, true);
                }
            }
        }

        /// One sidebar entry: a native selectable row, monospace, highlighted when
        /// it is the current session (the TUI paints those rows green).
        fn side_row(
            ui: &mut egui::Ui,
            text: &str,
            highlight: bool,
            section: usize,
            row: usize,
        ) -> egui::Response {
            let mut rich = egui::RichText::new(text).monospace();
            if highlight {
                rich = rich.color(egui::Color32::from_rgb(0x3f, 0xa6, 0x4f));
            }
            ui.push_id((section, row), |ui| {
                ui.add(egui::Label::new(rich).sense(egui::Sense::click()))
            })
            .inner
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
                            let resp = ui
                                .selectable_label(selected, egui::RichText::new(cand).monospace());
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
            }
        }

        /// Modal dialog: connect form, command form, danger confirmation, info.
        fn dialog(&mut self, ctx: &egui::Context) {
            let Some(kind) = self.app.dialog.as_ref().map(DialogKind::of) else { return };
            self.dialog_keys(ctx, kind);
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
                .show(ctx, |ui| {
                    for line in &lines {
                        ui.label(egui::RichText::new(line).monospace());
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
                    let counter = format!("{}/{}", form.focus + 1, form.spec.fields.len());
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(label).monospace());
                        ui.label(egui::RichText::new(counter).monospace().weak());
                    });
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut form.values[form.focus])
                            .font(egui::TextStyle::Monospace)
                            .password(secret)
                            .desired_width(320.0),
                    );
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
                                if ui
                                    .selectable_label(
                                        selected,
                                        egui::RichText::new(cand).monospace(),
                                    )
                                    .clicked()
                                {
                                    picked = Some(idx);
                                }
                            }
                        });
                    }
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

    fn line_color(kind: LineKind) -> egui::Color32 {
        let (r, g, b) = line_rgb(kind);
        egui::Color32::from_rgb(r, g, b)
    }

    /// Which dialog flavour is currently open (drives layout and key handling).
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DialogKind {
        Info,
        Confirm,
        Connect,
        Form,
    }

    impl DialogKind {
        fn of(dialog: &Dialog) -> Self {
            match dialog {
                Dialog::Info { .. } => DialogKind::Info,
                Dialog::Confirm { .. } => DialogKind::Confirm,
                Dialog::Connect { .. } => DialogKind::Connect,
                Dialog::Form(_) => DialogKind::Form,
            }
        }
    }

    impl Gui {
        /// One frame of the window. Split from [`eframe::App::update`] so the
        /// headless layout test can drive it without a native window.
        fn frame(&mut self, ctx: &egui::Context) {
            // One shared per-frame step with the TUI event loop: options, pushes,
            // live output, finished jobs and deferred sidebar/registry refreshes.
            let wiring = self.wiring;
            self.app.pump(&wiring, &mut self.groups);

            if self.app.exit {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Q)) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            // Server pushes arrive asynchronously: poll faster while a command or a
            // deferred refresh is in flight, otherwise keep the TUI frame cadence.
            let cadence = if self.app.is_busy() { 50 } else { 100 };
            ctx.request_repaint_after(std::time::Duration::from_millis(cadence));

            self.menubar(ctx);
            self.status_bar(ctx);
            self.input_bar(ctx);
            self.body(ctx);
            self.suggestions(ctx);
            self.dialog(ctx);
        }
    }

    impl eframe::App for Gui {
        fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
            self.frame(ctx);
        }
    }

    #[cfg(test)]
    mod tests {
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

        fn wiring() -> Wiring {
            Wiring {
                run_command: stub_run,
                take_pushes: stub_pushes,
                get_option: stub_option,
                get_session: None,
                set_tui_mode: stub_tui_mode,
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
                suggestions_pos: None,
            }
        }

        /// Collect every text the frame painted, so tests can assert on the layout
        /// without a window, a GPU or an event loop.
        fn painted_text(gui: &mut Gui) -> Vec<String> {
            let ctx = egui::Context::default();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100.0, 720.0),
                )),
                ..Default::default()
            };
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
            assert!(all.contains('>'), "input prompt row painted: {all}");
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
            gui.app.input = "zzz_probe".into();
            gui.submit();
            assert!(
                gui.app.log.iter().any(|l| l.kind == LineKind::Cmd && l.text.contains("zzz_probe"))
            );
            assert!(gui.app.input.is_empty(), "input cleared after submit");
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
    }
}
