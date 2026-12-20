//! Layout constants and colour mapping shared by the GUI front-end.
//!
//! Kept free of `eframe`/`egui` so the pure parts stay unit-testable in a normal
//! `cargo test -p cli` run (the GUI feature itself only needs `cargo check`).

use crate::tui::LineKind;

// Only the GUI feature consumes these helpers; the default TUI build keeps
// them compiled so `cargo test -p cli` still covers the pure mapping below.
/// Sidebar column width of the TUI layout, in character cells.
#[allow(dead_code)]
pub(crate) const SIDEBAR_CELLS: usize = 26;

/// Pixel width of the sidebar for a given monospace cell width.
///
/// The TUI fixes the sidebar at [`SIDEBAR_CELLS`] cells; the GUI keeps the same
/// proportion so the two front-ends line up row by row.
#[allow(dead_code)]
pub(crate) fn sidebar_width(cell_width: f32) -> f32 {
    SIDEBAR_CELLS as f32 * cell_width
}

/// Chat log colour for a line kind: the GUI equivalent of `LineKind::color`.
///
/// The TUI uses the terminal's indexed palette (cyan / yellow / bright black /
/// green); the GUI pins the same semantic roles to fixed RGB values so the log
/// stays readable on the dark system theme.
#[allow(dead_code)]
pub(crate) fn line_rgb(kind: LineKind) -> (u8, u8, u8) {
    match kind {
        LineKind::Cmd => (0x2a, 0xa1, 0x98),
        LineKind::Push => (0xd4, 0x9b, 0x2a),
        LineKind::System => (0x84, 0x8b, 0x91),
        LineKind::Result => (0x3f, 0xa6, 0x4f),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every log line kind keeps a distinct colour in the GUI palette.
    #[test]
    fn line_palette_covers_every_kind_distinctly() {
        let kinds = [LineKind::Cmd, LineKind::Push, LineKind::System, LineKind::Result];
        let colors: Vec<(u8, u8, u8)> = kinds.iter().map(|k| line_rgb(*k)).collect();
        for (i, a) in colors.iter().enumerate() {
            for b in colors.iter().skip(i + 1) {
                assert_ne!(a, b, "log line colours must stay distinguishable");
            }
        }
    }

    /// The sidebar keeps the TUI's 26-cell column for the default cell width.
    #[test]
    fn sidebar_keeps_the_tui_column_width() {
        assert_eq!(SIDEBAR_CELLS, 26);
        assert!((sidebar_width(8.0) - 208.0).abs() < f32::EPSILON);
    }
}
