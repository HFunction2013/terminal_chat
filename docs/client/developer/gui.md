# GUI front-end (`enable-gui`)

`--gui` opens a desktop window that mirrors the TUI layout one region at a time; each control the TUI paints itself is rendered with a native egui widget. This page covers the feature flag, the shared state machine it drives, and the rules for extending it.

## Feature flag

`crates/cli/Cargo.toml`:

```toml
[features]
default = ["enable-tui"]
enable-tui = ["dep:edit-tui"]
enable-gui = ["dep:eframe", "enable-tui"]
```

- The GUI reuses the TUI front-end (`crates/cli/src/tui.rs`) as its model layer, so `enable-gui` implies `enable-tui`; a GUI build is always REPL + TUI + GUI.
- `eframe`/`egui` stay **optional**, so a default build never compiles them.
- `crates/cli/src/gui.rs` holds the window (`#[cfg(feature = "enable-gui")] mod imp`); `crates/cli/src/gui_view.rs` holds the pure parts (sidebar width, log palette) that `cargo test -p cli` covers without the feature.
- `main.rs` gates both the module and the `--gui` branch on `enable-gui`; a build without it prints `GUI support is not compiled in; …` and exits with status 1.

## Shared state machine

```
main() → load cli_standard → apply_rc_files()
       → tui::Wiring::load(cli_core)          # one symbol table for both front-ends
       → (--gui)  gui::launch(&wiring, auto_connect=true?)
       → (--tui)  tui::run(&wiring, auto_connect?)
```

`Wiring` (`crates/cli/src/tui.rs`) owns every cli-core symbol: `run_command`, push drain, option getters, completion sources, registry queries, `set_tui_mode`, output drain. `Wiring::into_app()` builds the shared `App` (worker attached, sidebar sections seeded) and `App::pump()` performs one per-frame step: option snapshots, bottom fragments, queued pushes, live command output, finished jobs and deferred sidebar/registry refreshes.

The GUI frame loop is therefore:

1. `app.pump(&wiring, &mut groups)` — identical to one TUI event-loop iteration.
2. Draw the six regions (menu bar → status → prompt → body → completion floater → dialog).
3. `request_repaint_after(50 ms)` while `App::is_busy()`, otherwise `100 ms` (server pushes arrive asynchronously).

Never add a GUI-only command path. If something is missing from the window, extend `pump()` or the shared `App` — the TUI gets the change too, which is the point: the two front-ends must not drift.

## Region ↔ widget mapping

| TUI paint call | GUI widget |
| --- | --- |
| `draw_menubar` → `menubar_menu_button` | `egui::menu::bar` + `ui.menu_button`, visibility filtered by `tui::menu_item_visible` |
| `draw_body` sidebar → `row_button` header | header `Button` that toggles `App::side_open` |
| `draw_body` sidebar → `list_item` | monospace `Label` with `Sense::click()`; click inserts, double-click runs (via `App::handle_side_action`) |
| `draw_body` chat → `styled_label` | `egui::Label` coloured by `gui_view::line_rgb(LineKind)` |
| `draw_input` → `editline` | `egui::TextEdit::singleline` with `Gui::INPUT_ID` |
| `draw_suggestions` → floater list | `egui::Area` + `Frame::popup` + `selectable_label` rows |
| `draw_status` → `status_text` | bottom panel label |
| `draw_dialog` → `modal_begin` | `egui::Window` anchored centre, native fields and buttons |

Panel stacking order reproduces the TUI rows: `TopBottomPanel::top("tc-menubar")`, then `bottom("tc-status")`, then `bottom("tc-input")`, then `SidePanel::left("tc-sidebar")` and `CentralPanel`. egui stacks bottom panels bottom-up, so status ends up below the prompt.

Key bindings mirror `resolve_input_action` in the TUI: ↑/↓ drive completions, Shift+↑/↓ walk history, Tab accepts, Esc closes, Enter submits (`App::submit` → `execute_or_dialog`). Keys are consumed through `ctx.input_mut(|i| i.consume_key(..))` *before* the text field is built so they never leak into the buffer.

Two details keep those bindings reachable:

- **Shift is consumed before the bare arrow.** `egui::Modifiers::matches_logically` only rejects a pattern when the pattern requires a modifier the event lacks, so a `Modifiers::NONE + ArrowUp` pattern happily matches `SHIFT + ArrowUp`. `Gui::input_keys` therefore tests `SHIFT + Up/Down` first and only then `NONE + Up/Down`.
- **The prompt keeps the keyboard (`Gui::prompt_keys`).** `egui::Memory::begin_pass` treats *any* arrow key as focus-direction navigation, and a freshly requested focus widget still carries the default `EventFilter` (`vertical_arrows: false`) for one frame, so the first Shift+↑ after the window opens would move focus instead of walking history. `prompt_keys` is a sticky flag: dialogs, open menus and the sidebar keyboard mode clear it; having focus sets it; while it is set but focus has drifted, `Gui::input_keys` re-requests focus and handles the key anyway. The prompt itself only calls `request_focus` when `!resp.has_focus()`.

Frame order matters and is fixed: `App::pump` → `Gui::side_keys` → menu bar → status bar → prompt row → body (sidebar + log) → completion floater → dialog. Two rules follow from it:

- **Sidebar cursor.** Clicking a sidebar row sets `side_focus`; `Gui::side_rows` is rebuilt every frame in paint order, so `side_cursor` is an index into that vector and is clamped after the rebuild. While `side_focus` is set the focused row paints the TUI `> ` gutter and a green background. `side_keys` also watches for `Event::Text` and hands the keyboard back to the prompt (`memory.request_focus`) so typing is never swallowed by the sidebar.
- **Dialogs never see the key that opened them.** `Gui::frame` records `had_dialog` before drawing the prompt row, and `Gui::dialog(ctx, keys)` only consumes keys when the dialog already existed. Without this, the Enter that turned `about` into a modal closed it again in the same frame.

## Testing

The window itself is not unit-tested (it is egui's job to paint), but the two things that can regress are covered headlessly — no window, GPU or event loop:

- `gui::imp::tests::frame_paints_the_tui_regions` builds a `Gui` with stub core symbols, runs one frame through `egui::Context::run` on an in-memory `RawInput`, walks the returned shapes for text, and asserts the prompt row, sidebar header, sidebar entry and log lines were painted.
- `submitted_line_echoes_into_the_log` asserts Enter runs through `App::submit` and the `tc> …` echo line appears.
- `gui_view` tests pin the 26-cell sidebar width and that every log line kind keeps a distinct colour.
- `sidebar_cursor_marks_the_focused_row` asserts the `> ` gutter appears only while the sidebar owns the keyboard and that typing releases it.
- `info_dialog_paints_as_a_window` asserts a registry dialog is a real window with its title and body.
- `shift_up_and_down_walk_history_in_the_prompt` feeds `Event::Key { Shift+ArrowUp/Down }` into consecutive frames of one `egui::Context` and asserts the recall order (`msg hi` → `connect` → `msg hi` → empty). It is the regression test for both traps above: it fails if the arrow order flips or if focus stealing comes back.

The helpers run **two frames per `egui::Context`**: areas and windows measure themselves on the frame they first appear, so a single frame would report an empty dialog.

Run them with:

```
cargo test -p cli --features enable-gui
```

CI keeps the `gui-build` job honest: `cargo tree -p cli --features enable-gui` must show `eframe`, and the `no-tui-build` job requires `edit-tui` to be absent. Keep those guards when adding a variant — a `cargo check` that compiled a stub looks exactly like one that worked.

## Adding UI

Registry concepts only. A new panel section, menu group, form or status fragment must come from the plugin registries (`get_menu_items`, `get_form_spec`, `get_side_sections`, `get_side_items`, `get_bottom_fragments`), which both front-ends already consume. A GUI widget that knows a specific plugin breaks the registry-only rule in [README.md](README.md).
