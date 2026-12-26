//! Optional GUI front-end (feature `enable-gui`, egui/eframe).
//!
//! The window is a **1:1 mirror of the TUI layout**: the same menu bar, the same
//! 26-cell sidebar with its registry-driven sections, the same chat log, the same
//! `/` input row and the same bottom status bar, in the same stacking order. The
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

#[cfg(feature = "enable-gui")]
mod imp {
    include!("imp_a.rs");
    include!("imp_b1.rs");
    include!("imp_b2.rs");
    include!("imp_c.rs");

    #[cfg(test)]
    mod tests {
        include!("imp_tests.rs");
    }
}
