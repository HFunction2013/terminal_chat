//! Active front-end state and command-frontend masks.
//!
//! One core instance serves REPL, TUI and GUI. The host records which front end
//! is running (`tc_cli_set_tui_mode` / `tc_cli_set_gui_mode`) so the core
//! command table can enforce each command's `type` list at runtime: dispatch
//! rejects commands unavailable in the active front end, and completion only
//! lists commands available there.
//!
//! `type` items are case-sensitive: `repl`, `tui`, `gui`, and `ui` (which
//! matches TUI and GUI together).

use safer_ffi::ffi_export;
use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) const FRONT_REPL: u8 = 1;
pub(crate) const FRONT_TUI: u8 = 2;
pub(crate) const FRONT_GUI: u8 = 4;
/// `ui` covers both windowed front ends (TUI and GUI).
pub(crate) const FRONT_UI: u8 = FRONT_TUI | FRONT_GUI;
pub(crate) const FRONT_ALL: u8 = FRONT_REPL | FRONT_TUI | FRONT_GUI;

/// The front end currently hosting the core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Frontend {
    Repl,
    Tui,
    Gui,
}

impl Frontend {
    pub(crate) fn current() -> Self {
        if GUI_MODE.load(Ordering::SeqCst) {
            Self::Gui
        } else if crate::print_content::tui_mode_enabled() {
            Self::Tui
        } else {
            Self::Repl
        }
    }

    pub(crate) fn bit(self) -> u8 {
        match self {
            Self::Repl => FRONT_REPL,
            Self::Tui => FRONT_TUI,
            Self::Gui => FRONT_GUI,
        }
    }
}

/// Whether the host window loop is active. Checked before the generic TUI flag
/// because the GUI turns on TUI-mode output buffering as well.
static GUI_MODE: AtomicBool = AtomicBool::new(false);

/// Record the active GUI state (`true` while the window loop runs).
#[ffi_export]
pub fn tc_cli_set_gui_mode(enabled: bool) {
    GUI_MODE.store(enabled, Ordering::SeqCst);
}

/// Convert a YAML `type` list into a front-end mask.
///
/// A missing or empty list means every front end. Unknown items are ignored;
/// a list with no recognized item falls back to every front end so malformed
/// external plugin metadata does not silently hide a command. Matching is
/// case-sensitive.
pub(crate) fn mask_for_types(types: Option<&[String]>) -> u8 {
    let Some(list) = types else { return FRONT_ALL };
    if list.is_empty() {
        return FRONT_ALL;
    }
    let mut mask = 0u8;
    for kind in list {
        mask |= match kind.as_str() {
            "repl" => FRONT_REPL,
            "tui" => FRONT_TUI,
            "gui" => FRONT_GUI,
            "ui" => FRONT_UI,
            _ => 0,
        };
    }
    if mask == 0 { FRONT_ALL } else { mask }
}

#[cfg(test)]
pub(crate) static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn type_lists_map_to_frontend_masks() {
        assert_eq!(mask_for_types(None), FRONT_ALL);
        assert_eq!(mask_for_types(Some(&[])), FRONT_ALL);
        assert_eq!(mask_for_types(Some(&list(&["repl"]))), FRONT_REPL);
        assert_eq!(mask_for_types(Some(&list(&["tui"]))), FRONT_TUI);
        assert_eq!(mask_for_types(Some(&list(&["gui"]))), FRONT_GUI);
        assert_eq!(mask_for_types(Some(&list(&["ui"]))), FRONT_UI);
        assert_eq!(mask_for_types(Some(&list(&["repl", "ui"]))), FRONT_ALL);
        assert_eq!(mask_for_types(Some(&list(&["tui", "gui"]))), FRONT_UI);
        // Matching is case-sensitive; unrecognized lists fall back to all.
        assert_eq!(mask_for_types(Some(&list(&["REPL"]))), FRONT_ALL);
        assert_eq!(mask_for_types(Some(&list(&["Repl"]))), FRONT_ALL);
    }

    #[test]
    fn gui_flag_takes_precedence_over_tui_mode() {
        let _guard = TEST_LOCK.lock().unwrap();
        crate::print_content::tc_cli_set_tui_mode(false);
        tc_cli_set_gui_mode(false);
        assert_eq!(Frontend::current(), Frontend::Repl);
        crate::print_content::tc_cli_set_tui_mode(true);
        assert_eq!(Frontend::current(), Frontend::Tui);
        tc_cli_set_gui_mode(true);
        assert_eq!(Frontend::current(), Frontend::Gui);
        tc_cli_set_gui_mode(false);
        assert_eq!(Frontend::current(), Frontend::Tui);
        crate::print_content::tc_cli_set_tui_mode(false);
        assert_eq!(Frontend::current(), Frontend::Repl);
    }
}
