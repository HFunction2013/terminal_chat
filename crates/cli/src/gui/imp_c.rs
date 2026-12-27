    fn line_color(kind: LineKind) -> egui::Color32 {
        let (r, g, b) = line_rgb(kind);
        egui::Color32::from_rgb(r, g, b)
    }

    /// Which dialog flavour is currently open (drives layout and key handling).
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DialogKind {
        Info,
        Confirm,
        Form,
    }

    impl DialogKind {
        fn of(dialog: &Dialog) -> Self {
            match dialog {
                Dialog::Info { .. } => DialogKind::Info,
                Dialog::Confirm { .. } => DialogKind::Confirm,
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
            // Execute actions queued by sidebar/status clicks in this frame.
            if let Some(argv) = self.app.pending_side_cmd.take() {
                let wiring = self.wiring;
                crate::tui::run_argv(
                    &mut self.app,
                    &wiring.run_command,
                    &wiring.output_drain,
                    &argv,
                    false,
                    false,
                );
            }
        }
    }

    impl eframe::App for Gui {
        fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
            self.frame(ctx);
        }
    }

