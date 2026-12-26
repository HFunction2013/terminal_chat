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

