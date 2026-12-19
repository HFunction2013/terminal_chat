//! Optional GUI front-end (feature `enable-gui`, egui/eframe).
//!
//! The GUI reuses the same command pipeline as the REPL and TUI: a line is
//! split into words, handed to cli-core's `run_command` hook, and the output
//! that core buffers (TUI output mode) is drained back into the window. It is
//! therefore not a second implementation of the client — plugins, completion
//! metadata and settings all behave identically.

/// Launch the GUI. Without `enable-gui` this reports the missing feature.
#[cfg(feature = "enable-gui")]
pub fn launch() -> Result<(), String> {
    imp::run()
}

/// Launch the GUI. Without `enable-gui` this reports the missing feature.
#[cfg(not(feature = "enable-gui"))]
pub fn launch() -> Result<(), String> {
    Err("GUI support is not compiled in; rebuild with `--features enable-gui`".into())
}

#[cfg(feature = "enable-gui")]
mod imp {
    use cli_core_types::RunCommandFn;
    use eframe::egui;
    use safer_ffi::prelude::*;
    use std::sync::mpsc::{Receiver, channel};

    pub(super) fn run() -> Result<(), String> {
        // Command output is buffered by core while TUI mode is on; the GUI
        // drains that buffer instead of letting `println!` write to a stdout
        // nobody is looking at.
        set_tui_mode(true);

        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([960.0, 640.0])
                .with_min_inner_size([600.0, 400.0])
                .with_title("terminal_chat"),
            ..Default::default()
        };
        let result =
            eframe::run_native("terminal_chat", options, Box::new(|_cc| Ok(Box::<App>::default())));
        set_tui_mode(false);
        result.map_err(|e| e.to_string())
    }

    fn core_lib() -> Result<&'static libloading::Library, String> {
        crate::try_get_cli_core().ok_or_else(|| "cli-core library not found".to_string())
    }

    fn set_tui_mode(enabled: bool) {
        let Ok(lib) = core_lib() else { return };
        type SetTuiModeFn = extern "C" fn(bool);
        if let Ok(f) = unsafe { lib.get::<SetTuiModeFn>(b"tc_cli_set_tui_mode\0") } {
            f(enabled);
        }
    }

    fn drain_output() -> Vec<String> {
        let Ok(lib) = core_lib() else { return Vec::new() };
        type DrainFn = extern "C" fn() -> safer_ffi::Vec<safer_ffi::String>;
        let Ok(drain) = (unsafe { lib.get::<DrainFn>(b"tc_cli_output_drain\0") }) else {
            return Vec::new();
        };
        let items: Vec<safer_ffi::String> = drain().into();
        items.into_iter().map(|s| s.to_string()).collect()
    }

    /// Run one command line, returning the lines it printed.
    fn run_line(line: &str) -> Vec<String> {
        let words = match shell_words::split(line) {
            Ok(w) if !w.is_empty() => w,
            Ok(_) => return Vec::new(),
            Err(err) => return vec![format!("parse error: {err}")],
        };
        let Ok(lib) = core_lib() else { return vec!["cli-core library not found".into()] };
        let Ok(run_command) = (unsafe { lib.get::<RunCommandFn>(b"run_command\0") }) else {
            return vec!["core has no command runner".into()];
        };

        let args: safer_ffi::Vec<safer_ffi::String> =
            words.iter().map(|w| w.as_str().into()).collect::<Vec<_>>().into();
        let result = run_command(&args);
        let mut lines = drain_output();
        if result.code != 0 {
            let message = result.message.to_string();
            if !message.is_empty() {
                lines.push(format!("error: {message}"));
            }
        }
        lines
    }

    #[derive(Default)]
    struct App {
        lines: Vec<String>,
        input: String,
        history: Vec<String>,
        history_pos: Option<usize>,
        busy: bool,
        reply_rx: Option<Receiver<Vec<String>>>,
    }

    impl App {
        fn push_lines(&mut self, new_lines: Vec<String>) {
            self.lines.extend(new_lines);
            // Keep the scrollback bounded; the terminal keeps a much longer
            // history but a GUI window does not need unlimited text.
            const LIMIT: usize = 5000;
            if self.lines.len() > LIMIT {
                let drop = self.lines.len() - LIMIT;
                self.lines.drain(0..drop);
            }
        }

        fn submit(&mut self) {
            let line = self.input.trim().to_string();
            if line.is_empty() {
                return;
            }
            self.history.push(line.clone());
            self.history_pos = None;
            self.input.clear();
            self.push_lines(vec![format!("> {line}")]);

            if line == "quit" || line == "exit" {
                self.push_lines(vec!["close the window to exit".into()]);
                return;
            }

            // Run on a worker thread: network commands block, and blocking the
            // UI thread would freeze the window.
            let (tx, rx) = channel::<Vec<String>>();
            self.reply_rx = Some(rx);
            self.busy = true;
            std::thread::spawn(move || {
                let out = run_line(&line);
                let _ = tx.send(out);
            });
        }

        fn poll(&mut self) {
            let Some(rx) = &self.reply_rx else { return };
            match rx.try_recv() {
                Ok(lines) => {
                    self.busy = false;
                    self.push_lines(lines);
                    self.reply_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.busy = false;
                    self.reply_rx = None;
                }
            }
        }

        fn recall(&mut self, delta: isize) {
            if self.history.is_empty() {
                return;
            }
            let last = self.history.len() - 1;
            let next = match (self.history_pos, delta) {
                (None, -1) => Some(last),
                (Some(0), -1) => Some(0),
                (Some(i), -1) => Some(i.saturating_sub(1)),
                (Some(i), 1) if i < last => Some(i + 1),
                (Some(_), 1) => None,
                (pos, _) => pos,
            };
            self.history_pos = next;
            self.input = match next {
                Some(i) => self.history[i].clone(),
                None => String::new(),
            };
        }
    }

    impl eframe::App for App {
        fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
            self.poll();
            if self.busy {
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
            }

            egui::TopBottomPanel::top("status").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("terminal_chat");
                    ui.separator();
                    ui.label(if self.busy { "running…" } else { "idle" });
                    ui.separator();
                    ui.label("type `help` for commands; ↑/↓ recalls history");
                });
            });

            egui::TopBottomPanel::bottom("input").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.input)
                            .hint_text("command")
                            .desired_width(f32::INFINITY)
                            .font(egui::TextStyle::Monospace),
                    );
                    response.request_focus();
                    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        self.submit();
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                        self.recall(-1);
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                        self.recall(1);
                    }
                    if ui.button("Send").clicked() {
                        self.submit();
                    }
                });
            });

            egui::CentralPanel::default().show(ctx, |ui| {
                egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                    for line in &self.lines {
                        ui.monospace(line);
                    }
                });
            });
        }
    }
}
