//! Host-side Notification view models and text layout helpers (#206).
//!
//! Core owns the notification stack and dynamic entries; the host reads flat
//! `Out<Vec<String>>` snapshots every frame and renders them in the status bar
//! and the right-side notification bar (TUI + GUI share these helpers).

use safer_ffi::prelude::*;
use std::mem::ManuallyDrop;

pub use crate::host_api::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationEntry {
    pub id: String,
    pub expanded: bool,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicEntry {
    pub id: String,
    pub text: String,
}

pub fn fetch_notifications(f: Option<&GetNotificationsFn>) -> Vec<NotificationEntry> {
    let Some(f) = f else { return Vec::new() };
    let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
        ManuallyDrop::new(Vec::new().into());
    let _ = unsafe { f(Out::from(&mut buf)) };
    let items: Vec<safer_ffi::String> = ManuallyDrop::into_inner(buf).into();
    items.into_iter().filter_map(|row| parse_notification_row(&row.to_string())).collect()
}

pub fn fetch_dynamic_notifications(f: Option<&GetDynamicNotificationsFn>) -> Vec<DynamicEntry> {
    let Some(f) = f else { return Vec::new() };
    let mut buf: ManuallyDrop<safer_ffi::vec::Vec<safer_ffi::String>> =
        ManuallyDrop::new(Vec::new().into());
    let _ = unsafe { f(Out::from(&mut buf)) };
    let items: Vec<safer_ffi::String> = ManuallyDrop::into_inner(buf).into();
    items.into_iter().filter_map(|row| parse_dynamic_row(&row.to_string())).collect()
}

pub fn parse_notification_row(row: &str) -> Option<NotificationEntry> {
    let (id, rest) = row.split_once('|')?;
    let (expanded, text) = rest.split_once('|')?;
    if id.is_empty() {
        return None;
    }
    Some(NotificationEntry {
        id: id.to_string(),
        expanded: expanded.trim() != "0",
        text: text.to_string(),
    })
}

pub fn parse_dynamic_row(row: &str) -> Option<DynamicEntry> {
    let (id, text) = row.split_once('|')?;
    if id.is_empty() {
        return None;
    }
    Some(DynamicEntry { id: id.to_string(), text: text.to_string() })
}

/// `N [count]` status-bar badge; stack sizes of 100+ collapse to `99+`.
pub fn badge(count: usize) -> String {
    if count >= 100 { "N [99+]".to_string() } else { format!("N [{count}]") }
}

/// Large glyph spinner in the style of gh CLI's network-request spinner.
pub fn spinner(frame: usize) -> &'static str {
    const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    FRAMES[frame % FRAMES.len()]
}

fn char_width(c: char) -> usize {
    let cp = c as u32;
    if cp == 0 {
        0
    } else if (0x1100..=0x115f).contains(&cp)
        || (0x2e80..=0xa4cf).contains(&cp)
        || (0xac00..=0xd7a3).contains(&cp)
        || (0xf900..=0xfaff).contains(&cp)
        || (0xfe30..=0xfe6f).contains(&cp)
        || (0xff00..=0xff60).contains(&cp)
        || (0xffe0..=0xffe6).contains(&cp)
    {
        2
    } else {
        1
    }
}

pub fn text_width(s: &str) -> usize {
    s.chars().map(char_width).sum()
}

/// Truncate to at most `width` terminal cells, marking truncation with `…`.
pub fn ellipsize(s: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if text_width(s) <= width {
        return s.to_string();
    }
    let budget = width.saturating_sub(1);
    let mut out = String::new();
    let mut used = 0;
    for c in s.chars() {
        let w = char_width(c);
        if used + w > budget {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    out
}

fn wrap_line(line: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![String::new()];
    }
    if text_width(line) <= width {
        return vec![line.to_string()];
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut used = 0;
    for c in line.chars() {
        let w = char_width(c);
        if used + w > width && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
            used = 0;
        }
        cur.push(c);
        used += w;
    }
    if !cur.is_empty() || out.is_empty() {
        out.push(cur);
    }
    out
}

/// Render preview lines: collapsed entries show at most 3 lines and put an
/// ellipsis on the third line when more content remains; expanded entries show
/// every line. Returns `(lines, was_truncated)`.
pub fn preview_lines(text: &str, expanded: bool, width: usize) -> (Vec<String>, bool) {
    let width = width.max(4);
    let mut all = Vec::new();
    for line in text.split('\n') {
        all.extend(wrap_line(line, width));
    }
    if all.is_empty() {
        all.push(String::new());
    }
    let truncated = all.len() > 3;
    if expanded || !truncated {
        return (all, false);
    }
    let mut lines: Vec<String> = all.into_iter().take(3).collect();
    if let Some(last) = lines.last_mut() {
        *last = ellipsize(&format!("{last}…"), width);
    }
    (lines, true)
}

/// Status-bar middle segment for dynamic notifications. Messages share the
/// remaining space evenly and each is ellipsized when it does not fit.
pub fn dynamic_status_line(entries: &[DynamicEntry], available: usize, frame: usize) -> String {
    if entries.is_empty() || available == 0 {
        return String::new();
    }
    let rendered: Vec<String> =
        entries.iter().map(|e| format!("{} {}", spinner(frame), e.text)).collect();
    let joined = rendered.join("  ");
    if text_width(&joined) <= available {
        return joined;
    }
    let n = rendered.len();
    let per = (available / n).max(4);
    let parts: Vec<String> = rendered.iter().map(|s| ellipsize(s, per)).collect();
    let line = parts.join(" ");
    ellipsize(&line, available)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rows_badge_and_preview() {
        let n = parse_notification_row("7|1|!! hello|world").unwrap();
        assert_eq!(n.id, "7");
        assert!(n.expanded);
        assert_eq!(n.text, "!! hello|world");
        let d = parse_dynamic_row("job|Downloading... (92.3%)").unwrap();
        assert_eq!(d.text, "Downloading... (92.3%)");
        assert_eq!(badge(0), "N [0]");
        assert_eq!(badge(99), "N [99]");
        assert_eq!(badge(100), "N [99+]");
        let (lines, truncated) = preview_lines("a\nb\nc\nd\ne", false, 20);
        assert_eq!(lines.len(), 3);
        assert!(truncated);
        assert!(lines[2].ends_with('…'));
        let (lines, truncated) = preview_lines("a\nb\nc\nd\ne", true, 20);
        assert_eq!(lines.len(), 5);
        assert!(!truncated);
        assert!(dynamic_status_line(std::slice::from_ref(&d), 40, 0).starts_with('⠋'));
        assert!(text_width(&dynamic_status_line(&[d], 6, 0)) <= 6);
    }
}
