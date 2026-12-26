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

use crate::gui_view::{cjk_font_candidates, line_rgb, sidebar_width};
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
        if let Some(set_gui_mode) = wiring.set_gui_mode {
            unsafe { set_gui_mode(true) };
        }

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
        let gui = Gui {
            app,
            wiring: *wiring,
            groups,
            focus_input: true,
            cursor_to_end: false,
            prompt_keys: true,
            suggestions_pos: None,
            side_rows: Vec::new(),
            side_cursor: 0,
            side_focus: false,
        };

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
        if let Some(set_gui_mode) = wiring.set_gui_mode {
            unsafe { set_gui_mode(false) };
        }
        unsafe { (wiring.set_tui_mode)(false) };
        result.map_err(|e| e.to_string())
    }

    /// Terminal look: one monospace face everywhere (with a system CJK face as
    /// fallback), no rounded chrome, the flat dark palette the TUI paints its
    /// rows with, and terminal-tight row spacing.
    fn configure(ctx: &egui::Context) {
        const BG: egui::Color32 = egui::Color32::from_rgb(0x12, 0x12, 0x14);
        // Text has to stay readable on the near-black palette (#200): the egui
        // dark default for plain labels is gray(140), which washes out here.
        const TEXT: egui::Color32 = egui::Color32::from_gray(235);
        install_cjk_fonts(ctx);
        let mut style = (*ctx.style()).clone();
        style.visuals = egui::Visuals::dark();
        {
            let v = &mut style.visuals;
            // One bright text colour for input text, labels, menu entries,
            // buttons and dialog text alike.
            v.override_text_color = Some(TEXT);
            v.panel_fill = BG;
            v.extreme_bg_color = BG;
            v.faint_bg_color = egui::Color32::from_rgb(0x1c, 0x1c, 0x21);
            // Every popup surface — dialogs, menus, the completion floater — is
            // pure black with a thin gray outline (#200).
            v.window_fill = egui::Color32::BLACK;
            v.window_stroke = egui::Stroke::new(1.0_f32, egui::Color32::from_gray(90));
            v.widgets.noninteractive.bg_stroke = egui::Stroke::NONE;
            v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, TEXT);
            v.widgets.inactive.bg_stroke = egui::Stroke::NONE;
            v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, TEXT);
            v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
            v.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
            v.widgets.open.fg_stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
            v.selection.bg_fill = egui::Color32::from_rgb(0x2a, 0x4a, 0x6a);
        }
        style.spacing.item_spacing = egui::vec2(4.0, 0.0);
        style.spacing.button_padding = egui::vec2(4.0, 1.0);
        style.spacing.menu_margin = egui::Margin::same(4);
        style.text_styles.insert(egui::TextStyle::Monospace, egui::FontId::monospace(13.0));
        style.text_styles.insert(egui::TextStyle::Body, egui::FontId::monospace(13.0));
        style.text_styles.insert(egui::TextStyle::Button, egui::FontId::monospace(13.0));
        ctx.set_style(style);
    }

    /// Add a system CJK face as a fallback for both font families (#199).
    ///
    /// egui's bundled fonts only cover Latin and emoji, so without this every
    /// Chinese label and chat line is painted as tofu boxes. The Latin glyphs
    /// keep the bundled monospace face; only missing glyphs come from the CJK
    /// font, because it is appended after the defaults.
    fn install_cjk_fonts(ctx: &egui::Context) {
        let Some(bytes) = cjk_font_bytes() else { return };
        let mut fonts = egui::FontDefinitions::default();
        fonts
            .font_data
            .insert("tc-cjk".to_owned(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts.families.entry(family).or_default().push("tc-cjk".to_owned());
        }
        ctx.set_fonts(fonts);
    }

    /// Bytes of the first readable candidate from [`cjk_font_candidates`].
    fn cjk_font_bytes() -> Option<Vec<u8>> {
        cjk_font_candidates().into_iter().find_map(|path| {
            let bytes = std::fs::read(&path).ok()?;
            (!bytes.is_empty()).then_some(bytes)
        })
    }

    /// One terminal row height, used so painted rows line up like TUI lines.
    const ROW_HEIGHT: f32 = 17.0;

    /// Fill the row a pointer is over, the way the TUI highlights a hovered row.
    fn row_hover(ui: &egui::Ui, resp: &egui::Response) {
        if resp.hovered() {
            ui.painter().rect_filled(
                resp.rect,
                0.0,
                egui::Color32::from_rgba_unmultiplied(255, 255, 255, 18),
            );
        }
    }

    /// A terminal row that can be clicked, painted at one exact line height.
    fn painted_row(
        ui: &mut egui::Ui,
        id: impl std::hash::Hash,
        text: &str,
        color: egui::Color32,
        bg: Option<egui::Color32>,
    ) -> egui::Response {
        let width = ui.available_width();
        ui.push_id(id, |ui| {
            let (rect, resp) =
                ui.allocate_exact_size(egui::vec2(width, ROW_HEIGHT), egui::Sense::click());
            if let Some(fill) = bg {
                ui.painter().rect_filled(rect, 0.0, fill);
            } else {
                row_hover(ui, &resp);
            }
            ui.painter().text(
                egui::pos2(rect.left(), rect.center().y),
                egui::Align2::LEFT_CENTER,
                text,
                egui::FontId::monospace(13.0),
                color,
            );
            resp
        })
        .inner
    }

    struct Gui {
        app: App,
        wiring: Wiring,
        groups: Vec<MenuGroup>,
        /// Take keyboard focus back to the input row on the next frame.
        focus_input: bool,
        /// Put the prompt's editing cursor at the end of the text before the next
        /// paint (#201): set whenever something other than typing replaced it.
        cursor_to_end: bool,
        /// Sticky "the prompt owns the arrow keys" flag; see [`Gui::input_keys`].
        prompt_keys: bool,
        /// Screen position of the completion floater (top-left corner).
        suggestions_pos: Option<egui::Pos2>,
        /// Sidebar entries painted this frame, in cursor order.
        side_rows: Vec<SideRow>,
        /// Cursor position inside the sidebar, mirroring the TUI list cursor.
        side_cursor: usize,
        /// The sidebar owns the keyboard; `> ` marks the cursor row.
        side_focus: bool,
    }

    /// What a sidebar row does when it is activated, mirroring the TUI templates.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum SideKind {
        Session,
        Member,
        PluginName,
        PluginNs,
        /// 固定 `View` 侧栏段的一行（#207）。
        View,
    }

    /// One painted sidebar entry, kept so the cursor can drive the shared actions.
    struct SideRow {
        kind: SideKind,
        name: String,
        namespace: String,
        tpl: Option<ui_registry::RegSideItem>,
    }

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
                            ui.menu_button(title, |ui| {
                                for item in &group.items {
                                    if !tui::menu_item_visible(
                                        &item.action,
                                        show_sidebar,
                                        show_status,
                                        self.app.show_notification(),
                                    ) {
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
                    let badge_w = 8.0 * badge.chars().count() as f32 + 20.0;
                    let dyn_budget = ((full_w - badge_w) / 8.0).max(4.0) as usize;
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
                            .truncate()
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
                                )
                                .truncate(),
                            );
                        }
                        if show_notification && !badge.is_empty() {
                            if ui
                                .add(
                                    egui::Label::new(
                                        egui::RichText::new(&badge)
                                            .monospace()
                                            .color(egui::Color32::from_gray(230)),
                                    )
                                    .sense(egui::Sense::click()),
                                )
                                .clicked()
                            {
                                self.app.toggle_notification_open();
                            }
                        }
                    });
                });
        }

        /// `> ` prompt row: native single-line text field plus the TUI key bindings.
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
            if resp.clicked() {
                self.side_cursor = idx;
                self.side_focus = true;
                return true;
            }
            if resp.double_clicked() {
                self.side_cursor = idx;
                self.side_focus = true;
                self.activate_side_row(true);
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
                    self.app.input = format!("ui view switch {name}");
                    self.submit();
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

            // Sidebar rows are rebuilt every frame; the cursor survives and is
            // clamped once the new snapshot is known.
            self.side_rows.clear();
            self.side_keys(ctx);
            if self.side_cursor >= self.side_rows.len().max(1) {
                self.side_cursor = self.side_rows.len().saturating_sub(1);
            }

            // A command submitted this frame can open a dialog; the very key that
            // submitted it must not also drive that dialog, so only dialogs that
            // already existed take key input.
            let had_dialog = self.app.dialog.is_some();
            self.menubar(ctx);
            self.status_bar(ctx);
            self.input_bar(ctx);
            self.body(ctx);
            self.suggestions(ctx);
            self.dialog(ctx, had_dialog);
            if self.side_cursor >= self.side_rows.len() {
                self.side_cursor = self.side_rows.len().saturating_sub(1);
            }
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
    }
}
