//! Ctrl+Z / Ctrl+Y undo & redo for the REPL prompt (#215).
//!
//! The TUI and the GUI get real multi-level undo/redo from their text widgets
//! (`edit-tui` keeps a per-buffer history, egui's `TextEdit` has its own undoer).
//! rustyline 14 exposes undo as `Cmd::Undo` but has no redo command, so the REPL
//! keeps one redo snapshot: the line as it was immediately before the last undo,
//! restored by Ctrl+Y. The one-step limit is a rustyline constraint, not a
//! product choice.

use rustyline::{
    Cmd, ConditionalEventHandler, Editor, Event, EventContext, EventHandler, Helper, KeyEvent,
    Modifiers, Movement, RepeatCount, history::History,
};
use std::sync::{Arc, Mutex};

/// Shared single-step redo snapshot for one REPL editor.
#[derive(Default)]
pub(crate) struct ReplUndoRedo {
    /// Prompt content captured right before the most recent undo.
    redo: Mutex<Option<String>>,
}

impl ReplUndoRedo {
    /// Ctrl+Z: remember the current line as the redo target, then undo one step.
    pub(crate) fn undo(&self, line: &str) -> Cmd {
        *self.redo.lock().unwrap() = Some(line.to_string());
        Cmd::Undo(1)
    }

    /// Ctrl+Y: restore the remembered line. A no-op when nothing was undone or
    /// the snapshot was already consumed.
    pub(crate) fn redo(&self) -> Cmd {
        match self.redo.lock().unwrap().take() {
            Some(text) => Cmd::Replace(Movement::WholeBuffer, Some(text)),
            None => Cmd::Noop,
        }
    }
}

struct UndoHandler(Arc<ReplUndoRedo>);

impl ConditionalEventHandler for UndoHandler {
    fn handle(
        &self,
        _evt: &Event,
        _n: RepeatCount,
        _positive: bool,
        ctx: &EventContext,
    ) -> Option<Cmd> {
        Some(self.0.undo(ctx.line()))
    }
}

struct RedoHandler(Arc<ReplUndoRedo>);

impl ConditionalEventHandler for RedoHandler {
    fn handle(
        &self,
        _evt: &Event,
        _n: RepeatCount,
        _positive: bool,
        _ctx: &EventContext,
    ) -> Option<Cmd> {
        Some(self.0.redo())
    }
}

/// Bind Ctrl+Z / Ctrl+Y on the REPL editor.
///
/// Call once, right after the helper is installed, so the bindings also apply
/// to `readline_with_initial` (queued type-ahead lines).
pub(crate) fn install<H: Helper, I: History>(rl: &mut Editor<H, I>) -> Arc<ReplUndoRedo> {
    let state = Arc::new(ReplUndoRedo::default());
    rl.bind_sequence(
        KeyEvent::new('\u{1a}', Modifiers::CTRL),
        EventHandler::Conditional(Box::new(UndoHandler(Arc::clone(&state)))),
    );
    rl.bind_sequence(
        KeyEvent::new('\u{19}', Modifiers::CTRL),
        EventHandler::Conditional(Box::new(RedoHandler(Arc::clone(&state)))),
    );
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_remembers_the_line_and_redo_restores_it_once() {
        let state = ReplUndoRedo::default();
        assert!(matches!(state.undo("ecoh hi"), Cmd::Undo(1)));

        match state.redo() {
            Cmd::Replace(Movement::WholeBuffer, Some(text)) => assert_eq!(text, "ecoh hi"),
            _ => panic!("redo must restore the remembered line"),
        }
        // The snapshot is consumed: a second redo has nothing to restore.
        assert!(matches!(state.redo(), Cmd::Noop));
    }

    #[test]
    fn redo_without_a_prior_undo_is_a_noop() {
        let state = ReplUndoRedo::default();
        assert!(matches!(state.redo(), Cmd::Noop));
    }
}
