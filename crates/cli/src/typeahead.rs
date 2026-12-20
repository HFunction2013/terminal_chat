//! Type-ahead buffer for the REPL (#196).
//!
//! While a REPL command runs, the prompt is not drawn (plugin output is written
//! straight to the terminal), but the terminal is back in its normal mode, so
//! anything typed during that window has to go somewhere. [`PendingInput`] is
//! the pure byte-to-line state machine; [`Capture`] switches stdin to a
//! no-echo, non-canonical mode for the wait so the kernel neither echoes nor
//! line-buffers the keys, and leaves the output flags alone so the command's
//! own output keeps its newline translation.
//!
//! Completed lines are replayed in order once the command finishes, and the
//! partially typed line is handed to the next prompt as its initial content.

use std::collections::VecDeque;
use std::io::IsTerminal;

/// Escape-sequence tracker: arrow keys and other special keys arrive as
/// `ESC [ ... final` (CSI) or `ESC O x` (SS3) and are dropped from the buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Esc {
    #[default]
    None,
    AfterEsc,
    InSequence,
}

/// Bytes typed while a command is running, turned into whole lines plus the
/// line still being edited.
#[derive(Debug, Default)]
pub(crate) struct PendingInput {
    lines: VecDeque<String>,
    partial: String,
    /// Bytes of a UTF-8 sequence split across reads.
    raw: Vec<u8>,
    esc: Esc,
}

impl PendingInput {
    /// Feed raw terminal bytes.
    pub(crate) fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            match self.esc {
                Esc::AfterEsc => {
                    // `ESC [` (CSI) and `ESC O` (SS3) are sequences; any other
                    // byte is an Alt+key chord, dropped together with the ESC.
                    self.esc = match b {
                        b'[' | b'O' => Esc::InSequence,
                        _ => Esc::None,
                    };
                }
                Esc::InSequence => {
                    // Final byte of a CSI/SS3 sequence is in 0x40..=0x7e.
                    if (0x40..=0x7e).contains(&b) {
                        self.esc = Esc::None;
                    }
                }
                Esc::None => self.feed_byte(b),
            }
        }
    }

    fn feed_byte(&mut self, b: u8) {
        match b {
            b'\r' | b'\n' => {
                let line = std::mem::take(&mut self.partial).trim().to_string();
                if !line.is_empty() {
                    self.lines.push_back(line);
                }
            }
            0x7f | 0x08 => {
                self.partial.pop();
            }
            // Ctrl+U: drop the partially typed line.
            0x15 => {
                self.partial.clear();
                self.raw.clear();
            }
            // ESC starts a sequence / chord, swallowed by the state machine.
            0x1b => self.esc = Esc::AfterEsc,
            // Ctrl+D, Ctrl+Z and other control bytes are ignored. Ctrl+C keeps
            // its signal role (ISIG is left on), so the running command can
            // still be interrupted.
            0x00..=0x1f => {}
            _ => {
                self.raw.push(b);
                match std::str::from_utf8(&self.raw) {
                    Ok(s) => {
                        self.partial.push_str(s);
                        self.raw.clear();
                    }
                    // Incomplete sequence: wait for the next byte.
                    Err(e) if e.error_len().is_none() => {}
                    // Invalid byte: drop it rather than corrupting the line.
                    Err(_) => self.raw.clear(),
                }
            }
        }
    }

    /// Next completed line, oldest first.
    pub(crate) fn pop_line(&mut self) -> Option<String> {
        self.lines.pop_front()
    }

    /// Whether a partially typed line (no Enter yet) is waiting.
    pub(crate) fn has_partial(&self) -> bool {
        !self.partial.is_empty()
    }

    /// Take the partially typed line to pre-fill the next prompt.
    pub(crate) fn take_partial(&mut self) -> String {
        self.raw.clear();
        self.esc = Esc::None;
        std::mem::take(&mut self.partial)
    }
}

/// Platform hook that reads keys while a command runs. `Capture::start`
/// returns `None` when stdin is not a terminal (pipes keep their own queue).
#[cfg(unix)]
mod sys {
    use super::*;

    /// Saved termios of stdin while the capture is active.
    pub(crate) struct Capture {
        saved: Option<libc::termios>,
    }

    impl Capture {
        /// Switch stdin to no-echo, non-canonical mode. Output flags stay as
        /// they are, so `\n` written by the command still becomes `\r\n`.
        pub(crate) fn start() -> Option<Self> {
            if !std::io::stdin().is_terminal() {
                return None;
            }
            unsafe {
                let mut term: libc::termios = std::mem::zeroed();
                if libc::tcgetattr(libc::STDIN_FILENO, &mut term) != 0 {
                    return None;
                }
                let saved = term;
                term.c_lflag &= !(libc::ICANON | libc::ECHO);
                term.c_cc[libc::VMIN] = 0;
                term.c_cc[libc::VTIME] = 0;
                if libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &term) != 0 {
                    return None;
                }
                Some(Self { saved: Some(saved) })
            }
        }

        /// Wait up to `timeout_ms` for bytes on stdin and append whatever is
        /// ready to `out`. No-op when the capture is inactive.
        pub(crate) fn read(&self, timeout_ms: i32, out: &mut Vec<u8>) {
            if self.saved.is_none() {
                return;
            }
            let mut pfd = libc::pollfd { fd: libc::STDIN_FILENO, events: libc::POLLIN, revents: 0 };
            let ready = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
            if ready <= 0 || (pfd.revents & libc::POLLIN) == 0 {
                return;
            }
            let mut buf = [0u8; 256];
            loop {
                let n = unsafe {
                    libc::read(
                        libc::STDIN_FILENO,
                        buf.as_mut_ptr().cast::<libc::c_void>(),
                        buf.len(),
                    )
                };
                if n > 0 {
                    out.extend_from_slice(&buf[..n as usize]);
                } else {
                    break;
                }
            }
        }
    }

    impl Drop for Capture {
        fn drop(&mut self) {
            if let Some(saved) = self.saved.take() {
                unsafe {
                    libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &saved);
                }
            }
        }
    }
}

#[cfg(windows)]
mod sys {
    use super::*;
    use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
    use windows_sys::Win32::System::Console::{
        ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT, GetConsoleMode, GetStdHandle, ReadConsoleW,
        STD_INPUT_HANDLE, SetConsoleMode,
    };
    use windows_sys::Win32::System::Threading::WaitForSingleObject;

    /// Saved console mode of stdin while the capture is active.
    pub(crate) struct Capture {
        handle: Option<windows_sys::Win32::Foundation::HANDLE>,
        saved: u32,
    }

    impl Capture {
        /// Clear line input and echo on the console input buffer; processed
        /// input (Ctrl+C as a signal) and output modes stay untouched.
        pub(crate) fn start() -> Option<Self> {
            if !std::io::stdin().is_terminal() {
                return None;
            }
            unsafe {
                let handle = GetStdHandle(STD_INPUT_HANDLE);
                if handle.is_null()
                    || handle == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE
                {
                    return None;
                }
                let mut mode = 0u32;
                if GetConsoleMode(handle, &mut mode) == 0 {
                    return None;
                }
                let saved = mode;
                let wanted = mode & !(ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT);
                if SetConsoleMode(handle, wanted) == 0 {
                    return None;
                }
                Some(Self { handle: Some(handle), saved })
            }
        }

        /// Wait up to `timeout_ms` for console input and append its UTF-8 bytes
        /// to `out`.
        pub(crate) fn read(&self, timeout_ms: i32, out: &mut Vec<u8>) {
            let Some(handle) = self.handle else { return };
            let ready = unsafe { WaitForSingleObject(handle, timeout_ms.max(0) as u32) };
            if ready != WAIT_OBJECT_0 {
                return;
            }
            let mut buf = [0u16; 128];
            let mut read = 0u32;
            let ok = unsafe {
                ReadConsoleW(
                    handle,
                    buf.as_mut_ptr().cast(),
                    buf.len() as u32,
                    &mut read,
                    std::ptr::null_mut(),
                )
            };
            if ok != 0 && read > 0 {
                out.extend_from_slice(String::from_utf16_lossy(&buf[..read as usize]).as_bytes());
            }
        }
    }

    impl Drop for Capture {
        fn drop(&mut self) {
            if let Some(handle) = self.handle.take() {
                unsafe {
                    SetConsoleMode(handle, self.saved);
                }
            }
        }
    }
}

pub(crate) use sys::Capture;

#[cfg(test)]
mod tests {
    use super::*;

    fn take_lines(p: &mut PendingInput) -> Vec<String> {
        let mut out = Vec::new();
        while let Some(line) = p.pop_line() {
            out.push(line);
        }
        out
    }

    #[test]
    fn completed_lines_queue_up_in_order() {
        let mut p = PendingInput::default();
        p.feed(b"about\r");
        p.feed(b"help\n");
        assert_eq!(take_lines(&mut p), vec!["about", "help"]);
        assert!(!p.has_partial());
    }

    #[test]
    fn partial_line_survives_until_enter() {
        let mut p = PendingInput::default();
        p.feed(b"abo");
        assert!(p.pop_line().is_none());
        assert!(p.has_partial());
        p.feed(b"ut");
        assert_eq!(p.take_partial(), "about");
        assert!(!p.has_partial());
        assert!(p.pop_line().is_none());
    }

    #[test]
    fn backspace_edits_and_ctrl_u_clears_the_partial_line() {
        let mut p = PendingInput::default();
        p.feed(b"abx\x7fout\r");
        assert_eq!(take_lines(&mut p), vec!["about"]);
        p.feed(b"junk\x15real\r");
        assert_eq!(take_lines(&mut p), vec!["real"]);
    }

    #[test]
    fn empty_lines_are_skipped() {
        let mut p = PendingInput::default();
        p.feed(b"\r\n\r   \r");
        assert!(take_lines(&mut p).is_empty());
    }

    #[test]
    fn escape_sequences_and_chords_are_dropped() {
        let mut p = PendingInput::default();
        // Up arrow (CSI A), F1 (SS3 P) and Alt+x must not leak into the line.
        p.feed(b"ab\x1b[Acd\x1bOP\x1bxef\r");
        assert_eq!(take_lines(&mut p), vec!["abcdef"]);
    }

    #[test]
    fn utf8_split_across_reads_and_multibyte_editing() {
        let mut p = PendingInput::default();
        let text = "连接".as_bytes();
        // Half a character carries no complete text yet and must not panic.
        p.feed(&text[..2]);
        assert!(!p.has_partial());
        p.feed(&text[2..]);
        assert!(p.has_partial());
        p.feed("好".as_bytes());
        // Backspace removes one whole character, not one byte.
        p.feed(b"\x7f\r");
        assert_eq!(take_lines(&mut p), vec!["连接"]);
    }

    #[test]
    fn capture_is_inactive_when_stdin_is_not_a_tty() {
        // Tests run with stdin redirected (or closed): start must decline and
        // read must not block or touch the terminal.
        if std::io::stdin().is_terminal() {
            return;
        }
        assert!(Capture::start().is_none());
        let mut bytes = Vec::new();
        if let Some(c) = Capture::start() {
            c.read(0, &mut bytes);
        }
        assert!(bytes.is_empty());
    }
}
